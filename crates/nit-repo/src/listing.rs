//! What git lists of a change: `git diff --raw -z` (each file's modes, ids, status and names)
//! and the untracked files. Every listing nit reads goes through here, so the one that stands in
//! for another (the watch's record of the checkout, git's own answer) is asked the same way.

use std::collections::{HashMap, HashSet};
use std::path::Path;

/// One file of `git diff --raw -z -M --no-abbrev`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry<'a> {
    pub old_mode: &'a str,
    pub new_mode: &'a str,
    pub old: &'a str,
    pub new: &'a str,
    /// The ids as git abbreviates them, from a listing without `--no-abbrev` ([`abbreviated`]).
    pub old_short: &'a str,
    pub new_short: &'a str,
    /// `M`, `A`, `D`, `R`, `T`, `C`, `U` or `X`.
    pub status: u8,
    /// A rename's similarity, `087`, as git lists it.
    pub score: &'a str,
    /// The path before, and after: the same but for a rename or a copy.
    pub from: &'a str,
    pub to: &'a str,
}

/// The files of `git diff --raw -z -M --no-abbrev`, in git's order. `None` when a name isn't
/// UTF-8 or the listing isn't one.
pub(crate) fn listed(raw: &[u8]) -> Option<Vec<Entry<'_>>> {
    let mut fields = raw.split(|&b| b == 0).filter(|f| !f.is_empty());
    let mut entries = Vec::new();
    while let Some(head) = fields.next() {
        // ":<mode> <mode> <id> <id> <status><score>", then its path or a rename's two.
        let head = std::str::from_utf8(head.strip_prefix(b":")?).ok()?;
        let mut words = head.split(' ');
        let (old_mode, new_mode, old, new, state) = (
            words.next()?,
            words.next()?,
            words.next()?,
            words.next()?,
            words.next()?,
        );
        let status = *state.as_bytes().first()?;
        let from = std::str::from_utf8(fields.next()?).ok()?;
        let to = if matches!(status, b'R' | b'C') {
            std::str::from_utf8(fields.next()?).ok()?
        } else {
            from
        };
        entries.push(Entry {
            old_mode,
            new_mode,
            old,
            new,
            old_short: "",
            new_short: "",
            status,
            score: &state[1..],
            from,
            to,
        });
    }
    Some(entries)
}

/// The listing's ids as git abbreviates them, from the same listing without `--no-abbrev`: git's
/// own lengths, unique among every object, where asking each id of gix reads the loose objects'
/// folders each time (most of the time nit took to write Linux's patch). `None` when the two
/// listings don't name the same files.
pub(crate) fn abbreviated<'a>(full: &mut [Entry<'a>], short: &'a [u8]) -> Option<()> {
    let short = listed(short)?;
    if short.len() != full.len() {
        return None;
    }
    for (e, s) in full.iter_mut().zip(short) {
        if (e.from, e.to, e.status) != (s.from, s.to, s.status)
            || !e.old.starts_with(s.old)
            || !e.new.starts_with(s.new)
        {
            return None;
        }
        (e.old_short, e.new_short) = (s.old, s.new);
    }
    Some(())
}

/// The range's listings against the working tree (`full`, and `short` without `--no-abbrev`),
/// from its listings against HEAD and from what the checkout changes against HEAD (`own`: `diff
/// --raw -z --no-abbrev HEAD`), so git reads the checkout once and not three times. A file the
/// checkout changed is listed without its new id, for git to write. `None` when the checkout adds
/// or deletes a file, or changes one the range adds, deletes, renames or copies: renames could
/// pair otherwise, so git lists the range against the checkout itself.
pub(crate) fn with_checkout(full: &[u8], short: &[u8], own: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let own = listed(own)?;
    if own.iter().any(|e| e.status != b'M') {
        return None;
    }
    let changed: HashMap<&str, &Entry<'_>> = own.iter().map(|e| (e.to, e)).collect();
    let (full, short) = (listed(full)?, listed(short)?);
    if full.len() != short.len()
        || full.iter().any(|e| {
            e.status != b'M' && (changed.contains_key(e.from) || changed.contains_key(e.to))
        })
    {
        return None;
    }
    let listed_too: HashSet<&str> = full.iter().map(|e| e.to).collect();
    // git lists by path, a rename where its new path is: the checkout's files go where theirs do.
    let mut only_own = own.iter().filter(|e| !listed_too.contains(e.to)).peekable();
    let (mut whole, mut abbrev) = (Vec::new(), Vec::new());
    let mut put = |e: &Entry<'_>, s: &Entry<'_>| {
        if let Some(c) = changed.get(e.to) {
            let unstored = "0".repeat(e.new.len().max(c.old.len()));
            listing_line(&mut whole, e, c.new_mode, &unstored);
            listing_line(&mut abbrev, s, c.new_mode, &unstored);
        } else {
            listing_line(&mut whole, e, e.new_mode, e.new);
            listing_line(&mut abbrev, s, s.new_mode, s.new);
        }
    };
    for (e, s) in full.iter().zip(&short) {
        while let Some(o) = only_own.next_if(|o| o.to.as_bytes() < e.to.as_bytes()) {
            put(o, o);
        }
        put(e, s);
    }
    for o in only_own {
        put(o, o);
    }
    Some((whole, abbrev))
}

/// One file of a `--raw -z` listing, with `new_mode` and `new` in place of its own.
fn listing_line(out: &mut Vec<u8>, e: &Entry<'_>, new_mode: &str, new: &str) {
    let head = format!(
        ":{} {new_mode} {} {new} {}{}",
        e.old_mode,
        e.old,
        char::from(e.status),
        e.score
    );
    out.extend_from_slice(head.as_bytes());
    out.push(0);
    out.extend_from_slice(e.from.as_bytes());
    out.push(0);
    if matches!(e.status, b'R' | b'C') {
        out.extend_from_slice(e.to.as_bytes());
        out.push(0);
    }
}

/// `git diff --no-ext-diff --raw -z -M` of `compared` (`<base> HEAD`, or `<base>` against the
/// working tree), with whole ids (`whole`) or git's abbreviations; `None` when git fails.
pub(crate) async fn range(root: &Path, compared: &[&str], whole: bool) -> Option<Vec<u8>> {
    let abbrev = whole.then_some("--no-abbrev");
    let asked = ["diff", "--no-ext-diff", "--raw", "-z", "-M"];
    crate::git::stdout(
        root,
        asked
            .into_iter()
            .chain(abbrev)
            .chain(compared.iter().copied()),
    )
    .await
}

/// What the checkout changes against HEAD, `diff --raw -z --no-abbrev HEAD`, of `paths` and what
/// is under them (all of it when there are none); `None` when git fails.
pub(crate) async fn changed_from_head(root: &Path, paths: &[String]) -> Option<Vec<u8>> {
    let asked = [
        "diff",
        "--no-ext-diff",
        "--raw",
        "-z",
        "--no-abbrev",
        "HEAD",
    ];
    crate::git::stdout(root, with_paths(&asked, paths)).await
}

/// The untracked files git doesn't ignore, of `paths` and what is under them (all of them when
/// there are none), NUL between names: a name a line each would come quoted for any letter
/// outside ASCII. `None` when git fails.
pub(crate) async fn untracked(root: &Path, paths: &[String]) -> Option<Vec<u8>> {
    let asked = ["ls-files", "-z", "--others", "--exclude-standard"];
    crate::git::stdout(root, with_paths(&asked, paths)).await
}

fn with_paths(asked: &[&str], paths: &[String]) -> Vec<String> {
    let mut args: Vec<String> = asked.iter().map(|a| (*a).to_owned()).collect();
    if !paths.is_empty() {
        args.push("--".to_owned());
        args.extend(paths.iter().cloned());
    }
    args
}

/// The names in NUL-separated output; `None` when one isn't text.
pub(crate) fn names<C: FromIterator<String>>(out: &[u8]) -> Option<C> {
    out.split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8(n.to_vec()).ok())
        .collect()
}

/// The paths an entry names: one, or a rename's or copy's two.
pub(crate) fn paths<'a>(e: &Entry<'a>) -> Vec<&'a str> {
    if matches!(e.status, b'R' | b'C') {
        vec![e.from, e.to]
    } else {
        vec![e.from]
    }
}
