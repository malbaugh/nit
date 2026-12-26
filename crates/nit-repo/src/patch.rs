//! git's patch for what a review changed, written here from git's objects instead of by git: the
//! same text, one file per core at a time (13,166 files of Linux: 0.2 s, where one git run takes
//! 2.4 s). git still lists the files and pairs renames (`git diff --raw -M`, [`listed`]); a file
//! this can't write as git would is left to git ([`write`] gives `None` for it): a submodule, a
//! changed mode or type, a file only the working tree has, a name git quotes, a diff driver
//! nit has no pattern for.
//!
//! Lines are compared with the histogram algorithm, as `git diff --histogram` does, and slid as
//! git's indent heuristic slides them: on Linux's 6.0 to 6.1 the hunks are the same as git's in
//! all but 10 of 11,531 files, where a closing brace lands one line apart. git's own runs are
//! asked for histogram too ([`crate::git::PATCH`]), so every patch nit shows reads alike.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, LazyLock};

use gix::bstr::ByteSlice;
use imara_diff::{Algorithm, Diff, InternedInput};
use rayon::prelude::*;
use regex::bytes::{Regex, RegexBuilder};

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

/// What a path's `diff` attribute says, from `git check-attr diff`: nothing, `diff`, `-diff`,
/// or a driver's name.
pub(crate) type Drivers = HashMap<String, String>;

/// A file's path and the start of it, as [`HEAD_BYTES`] of it.
pub(crate) type Head = (String, Vec<u8>);
/// Each file's start, by its path.
pub(crate) type Starts = HashMap<String, Arc<[u8]>>;

/// Each entry's part of the patch, as git writes it with nit's options ([`crate::git::PATCH`]),
/// or `None` where git must write it. Run on every core: call it off the async threads. The start
/// of each file it read is kept for [`heads`].
#[cfg(test)]
pub(crate) fn write(root: &Path, entries: &[Entry<'_>], drivers: &Drivers) -> Vec<Option<Vec<u8>>> {
    let Some(how) = how(root) else {
        return vec![None; entries.len()];
    };
    let written = write_each(root, &how, entries, drivers, |part| part, |_| true);
    let starts = written
        .iter()
        .flatten()
        .filter_map(|(_, start)| start.clone())
        .map(|(path, start)| (path, Arc::from(start)))
        .collect();
    keep_heads(root, starts);
    written
        .into_iter()
        .map(|w| w.map(|(part, _)| part))
        .collect()
}

/// What the repository's config asks of its patches, read now: from the config as it is, not
/// as the repository kept open was opened with it.
pub(crate) fn how(root: &Path) -> Option<Arc<How>> {
    crate::git::repo(root).map(|r| Arc::new(How::of(&r)))
}

/// The starts of the files a patch of `root` read, for [`heads`].
pub(crate) fn keep_heads(root: &Path, starts: Starts) {
    if let Ok(mut kept) = HEADS.lock() {
        kept.insert(root.to_owned(), Arc::new(starts));
    }
}

/// The `wanted` entries' parts, as [`write`] writes them, each handed to `keep` on the core that
/// wrote it (what it keeps of the part is all that stays), with the start of the file it read.
/// `None` for an entry not wanted, or one git must write.
pub(crate) fn write_each<T: Send>(
    root: &Path,
    how: &How,
    entries: &[Entry<'_>],
    drivers: &Drivers,
    keep: impl Fn(Vec<u8>) -> T + Sync,
    wanted: impl Fn(usize) -> bool + Sync,
) -> Vec<Option<(T, Option<Head>)>> {
    entries
        .par_iter()
        .enumerate()
        .map(|(i, e)| {
            if !wanted(i) {
                return None;
            }
            crate::git::with_repo(root, |r| part(r, how, e, drivers))
                .map(|(part, head)| (keep(part), head))
        })
        .collect()
}

/// One entry's part, written the way [`write_each`] wrote it.
pub(crate) fn write_one(
    root: &Path,
    how: &How,
    e: &Entry<'_>,
    drivers: &Drivers,
) -> Option<Vec<u8>> {
    crate::git::with_repo(root, |r| part(r, how, e, drivers)).map(|(part, _)| part)
}

impl How {
    /// What the way parts are written depends on in your config, for a patch's fingerprint and
    /// the rows kept of it: a driver's patterns or `binary` changing is another patch.
    pub(crate) fn key(&self) -> String {
        format!(
            "{} {} {} {}\n{}",
            self.context, self.between, self.crlf, self.big, self.drivers
        )
    }
}

/// An entry of a listing that outlives it.
pub(crate) struct Owned {
    old_mode: String,
    new_mode: String,
    old: String,
    new: String,
    old_short: String,
    new_short: String,
    status: u8,
    score: String,
    from: String,
    to: String,
}

impl Owned {
    pub(crate) fn of(e: &Entry<'_>) -> Self {
        Owned {
            old_mode: e.old_mode.to_owned(),
            new_mode: e.new_mode.to_owned(),
            old: e.old.to_owned(),
            new: e.new.to_owned(),
            old_short: e.old_short.to_owned(),
            new_short: e.new_short.to_owned(),
            status: e.status,
            score: e.score.to_owned(),
            from: e.from.to_owned(),
            to: e.to.to_owned(),
        }
    }

    pub(crate) fn entry(&self) -> Entry<'_> {
        Entry {
            old_mode: &self.old_mode,
            new_mode: &self.new_mode,
            old: &self.old,
            new: &self.new,
            old_short: &self.old_short,
            new_short: &self.new_short,
            status: self.status,
            score: &self.score,
            from: &self.from,
            to: &self.to,
        }
    }

    /// What its part is written from: its listing line.
    pub(crate) fn key(&self) -> String {
        format!(
            "{} {} {} {} {}{} {} {}",
            self.old_mode,
            self.new_mode,
            self.old,
            self.new,
            char::from(self.status),
            self.score,
            self.from,
            self.to
        )
    }
}

/// How much of a file's start is kept: what the categories read for a generated header.
pub(crate) const HEAD_BYTES: usize = 600;

/// The start of each file the last patch of each repository wrote, as committed or staged: read
/// once, for the patch, and not again for the categories.
static HEADS: LazyLock<std::sync::Mutex<HashMap<std::path::PathBuf, Arc<Starts>>>> =
    LazyLock::new(Default::default);

/// The starts of the files the last patch of `root` wrote, by path.
pub(crate) fn heads(root: &Path) -> Option<Arc<Starts>> {
    HEADS.lock().ok()?.get(root).cloned()
}

/// What the repository's config asks of a patch.
pub(crate) struct How {
    /// Lines of context around a change (`diff.context`) and how far apart two changes may be and
    /// still share a hunk (`diff.interHunkContext`).
    context: u32,
    between: u32,
    /// Each driver's function names, by its name; `None` for one git must write.
    funcs: HashMap<String, Option<Arc<Func>>>,
    /// What your config sets for each driver, in name order: the drivers' part of [`How::key`].
    drivers: String,
    /// `core.autocrlf` turns line ends of new files.
    crlf: bool,
    /// Past this many bytes git calls a file binary (`core.bigFileThreshold`).
    big: u64,
}

impl How {
    fn of(r: &gix::Repository) -> Self {
        let config = r.config_snapshot();
        let number = |key: &str, default: u32| {
            config
                .integer(key)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(default)
        };
        // The drivers your config names, each with its function names or none.
        let mut funcs: HashMap<String, Option<Arc<Func>>> = HashMap::new();
        let mut drivers = Vec::new();
        for section in config.sections_by_name("diff").into_iter().flatten() {
            let Some(name) = section.header().subsection_name() else {
                continue;
            };
            let name = name.to_str_lossy().into_owned();
            let body = section.body();
            let value = |key: &str| body.value(key).map(|v| v.to_str_lossy().into_owned());
            drivers.push(format!(
                "{name} {:?} {:?} {:?}",
                value("binary"),
                value("xfuncname"),
                value("funcname")
            ));
            let func = if body.value("binary").is_some_and(|v| is_true(&v)) {
                Some(Arc::new(Func::Binary))
            } else if let Some(x) = body.value("xfuncname") {
                Func::patterns(&x.to_str_lossy()).map(Arc::new)
            } else if body.value("funcname").is_some() {
                // A basic regular expression: git must read it.
                None
            } else {
                builtin(&name)
            };
            funcs.insert(name, func);
        }
        let crlf = config.string("core.autocrlf").is_some_and(|v| {
            v.eq_ignore_ascii_case(b"input") || config.boolean("core.autocrlf") == Some(true)
        });
        let big = config
            .integer("core.bigFileThreshold")
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(512 << 20);
        drivers.sort_unstable();
        How {
            context: number("diff.context", 3),
            between: number("diff.interHunkContext", 0),
            funcs,
            drivers: drivers.join("\n"),
            crlf,
            big,
        }
    }

    /// The function names for `path`'s `diff` attribute, `None` when git must write the file.
    fn func(&self, attribute: Option<&str>) -> Option<Arc<Func>> {
        match attribute {
            None | Some("set" | "unspecified" | "diff") => Some(Arc::clone(&DEFAULT)),
            Some("unset" | "-diff") => Some(Arc::new(Func::Binary)),
            Some(name) => match self.funcs.get(name) {
                Some(func) => func.clone(),
                None => builtin(name),
            },
        }
    }
}

fn is_true(v: &[u8]) -> bool {
    matches!(
        v.to_ascii_lowercase().as_slice(),
        b"true" | b"yes" | b"on" | b"1"
    )
}

/// How a file's hunks are labeled: the line above each that names where it is (a function, a
/// section), as git finds it.
enum Func {
    /// git's own rule without a driver: a line that starts with a letter, `_` or `$`.
    Default,
    /// A driver's patterns, tried in order; one marked `!` rules the line out.
    Patterns(Vec<(bool, Regex)>),
    /// Not text (`-diff`, or a driver with `binary = true`).
    Binary,
}

static DEFAULT: LazyLock<Arc<Func>> = LazyLock::new(|| Arc::new(Func::Default));

/// git keeps at most this many bytes of a function's line.
const FUNC_BYTES: usize = 80;

impl Func {
    /// An extended regular expression per line, as `diff.<driver>.xfuncname` holds them. `None`
    /// when one isn't a pattern Rust's regex reads.
    fn patterns(source: &str) -> Option<Self> {
        Self::patterns_cased(source, false)
    }

    /// [`Func::patterns`], letters matched in either case when `any_case`.
    fn patterns_cased(source: &str, any_case: bool) -> Option<Self> {
        let mut out = Vec::new();
        for line in source.split('\n').filter(|l| !l.is_empty()) {
            let (negate, pattern) = match line.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, line),
            };
            let re = RegexBuilder::new(pattern)
                .unicode(false)
                .case_insensitive(any_case)
                .build()
                .ok()?;
            out.push((negate, re));
        }
        Some(Func::Patterns(out))
    }

    /// The name this line gives the hunks below it, if it gives one.
    fn name<'l>(&self, line: &'l [u8]) -> Option<&'l [u8]> {
        match self {
            Func::Binary => None,
            Func::Default => {
                let first = *line.first()?;
                if !(first.is_ascii_alphabetic() || first == b'_' || first == b'$') {
                    return None;
                }
                Some(cut(line))
            }
            Func::Patterns(patterns) => {
                let line = line.strip_suffix(b"\n").unwrap_or(line);
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                for (negate, re) in patterns {
                    let Some(caps) = re.captures(line) else {
                        continue;
                    };
                    if *negate {
                        return None;
                    }
                    return Some(cut(caps.get(1).or_else(|| caps.get(0))?.as_bytes()));
                }
                None
            }
        }
    }
}

/// A function's line as git keeps it: its first [`FUNC_BYTES`] without the spaces they end with,
/// then without a letter of UTF-8 the cut split (a space before that letter stays, as in git).
fn cut(line: &[u8]) -> &[u8] {
    let kept = trim_end(&line[..line.len().min(FUNC_BYTES)]);
    // The last letter's first byte, and how many bytes its first byte says it has.
    let Some(lead) = kept.iter().rposition(|b| b & 0xc0 != 0x80) else {
        return kept;
    };
    let wants = match kept[lead] {
        b if b >= 0xf0 => 4,
        b if b >= 0xe0 => 3,
        b if b >= 0xc0 => 2,
        _ => 1,
    };
    if kept.len() - lead < wants {
        &kept[..lead]
    } else {
        kept
    }
}

fn trim_end(s: &[u8]) -> &[u8] {
    let end = s
        .iter()
        .rposition(|b| !b.is_ascii_whitespace() && *b != 0x0b)
        .map_or(0, |p| p + 1);
    &s[..end]
}

/// The drivers git has built in (git 2.50). nit writes its own patterns for these, checked
/// against git's hunks; a file with a driver nit has none for is written by git.
const BUILTIN: [&str; 26] = [
    "ada", "bash", "bibtex", "cpp", "csharp", "css", "dts", "elixir", "fortran", "fountain",
    "golang", "html", "ini", "java", "kotlin", "markdown", "matlab", "objc", "pascal", "perl",
    "php", "python", "ruby", "rust", "scheme", "tex",
];

/// nit's own patterns for git's built-in drivers: each driver's name, whether its letters match in
/// either case, and its patterns, one a line, as `diff.<driver>.xfuncname` holds them. Each finds
/// the lines git's finds, checked line by line against git's hunks; the first group, where a line
/// has it, is the name.
const OWN_PATTERNS: [(&str, bool, &str); 26] = [
            // A subprogram, package, protected object or task, not a renaming, an instance, a
            // separate body or a `with` clause.
            (
                "ada",
                true,
                "!^(?:.*[ \t])?(?:is[ \t]+new|renames|is[ \t]+separate)(?:[ \t].*)?$\n\
                 !^[ \t]*with[ \t].*$\n\
                 ^[ \t]*((?:procedure|function)[ \t]+.*)$\n\
                 ^[ \t]*((?:package|protected|task)[ \t]+.*)$",
            ),
            // A function, `name ()` or `function name`, and the rest of its line.
            (
                "bash",
                false,
                r"^[ \t]*((?:[a-zA-Z_][a-zA-Z0-9_]*[ \t]*\([ \t]*\)|function[ \t]+[a-zA-Z_][a-zA-Z0-9_]*(?:[ \t]*\([ \t]*\)|[ \t]+)).*$)",
            ),
            // An entry: its type and key.
            (
                "bibtex",
                false,
                "(@[a-zA-Z]+[ \t]*\\{?[ \t]*[^ \t\"@',\\\\#}{~%]*).*$",
            ),
            // C and C++: a line that starts a name at the left edge, but not a label (`out:`).
            (
                "cpp",
                false,
                "!^[ \t]*[A-Za-z_]\\w*:\\s*($|//|/\\*)\n^((::\\s*)?[A-Za-z_].*)$",
            ),
            // A method or property (two words or more, generics allowed), a type or a
            // namespace; not a line with a statement's keyword as a word of its own.
            (
                "csharp",
                false,
                concat!(
                    r"!(?:^|[ \t]+)(?:do|while|for|foreach|if|else|new|default|return|switch|case|throw|catch|using|lock|fixed)(?:[ \t(]+|$)",
                    "\n",
                    r"^[ \t]*((?:[\]\[[:alnum:]@_.](?:<[\]\[[:alnum:]@_, \t<>]+>)?)+(?:[ \t]+(?:[\]\[[:alnum:]@_.](?:<[\]\[[:alnum:]@_, \t<>]+>)?)+)+[ \t]*\([^;]*)$",
                    "\n",
                    r"^[ \t]*((?:[\]\[[:alnum:]@_.](?:<[\]\[[:alnum:]@_, \t<>]+>)?)+(?:[ \t]+(?:[\]\[[:alnum:]@_.](?:<[\]\[[:alnum:]@_, \t<>]+>)?)+)+[^;=:,()]*)$",
                    "\n",
                    r"^[ \t]*((?:(?:static|public|internal|private|protected|new|unsafe|sealed|abstract|partial)[ \t]+)*(?:class|enum|interface|struct|record)[ \t]+.*)$",
                    "\n",
                    r"^[ \t]*(namespace[ \t]+.*)$",
                ),
            ),
            // A rule's selector or an at-rule, not a declaration.
            (
                "css",
                true,
                "![:;][[:space:]]*$\n^[:\\[@.#]?[_a-z0-9].*$",
            ),
            // Device trees: a node (`name {`, `&label {`, `/ {`), not a property (`a = <1>;`).
            ("dts", false, "!;\n!=\n^[ \t]*((/[ \t]*\\{|&?[A-Za-z_]).*)"),
            // A definition (`def`, `defp`, `defmodule` …) or a test.
            (
                "elixir",
                false,
                "^[ \t]*((?:def(?:macro|module|impl|protocol|p)?|test)[ \t].*)$",
            ),
            // A program, module, block data, subroutine or function, or its end; not a comment.
            (
                "fortran",
                true,
                "!^(?:[C*]|[ \t]*!)\n\
                 !^[ \t]*MODULE[ \t]+PROCEDURE[ \t]\n\
                 ^[ \t]*((?:END[ \t]+)?(?:PROGRAM|MODULE|BLOCK[ \t]+DATA|(?:[^!'\" \t]+[ \t]+)*(?:SUBROUTINE|FUNCTION))[ \t]+[A-Z].*)$",
            ),
            // A scene heading.
            (
                "fountain",
                true,
                "^((?:\\.[^.]|(?:int|ext|est|int\\.?/ext|i/e)[. ]).*)$",
            ),
            // A function, or a struct or interface type.
            (
                "golang",
                false,
                "^[ \t]*(func[ \t]*.*(?:\\{[ \t]*)?)\n\
                 ^[ \t]*(type[ \t].*(?:struct|interface)[ \t]*(?:\\{[ \t]*)?)",
            ),
            // A heading.
            ("html", false, "^[ \t]*(<[Hh][1-6](?:[ \t].*)?>.*)$"),
            // A section's header, up to its closing bracket.
            ("ini", false, r"^[ \t]*\[[^\]]+\]"),
            // A type or a method, not a statement that looks like one.
            (
                "java",
                false,
                "!^[ \t]*(?:catch|do|for|if|instanceof|new|return|switch|throw|while)\n\
                 ^[ \t]*((?:[a-z-]+[ \t]+)*(?:class|enum|interface|record)[ \t]+.*)$\n\
                 ^[ \t]*((?:[A-Za-z_<>&][\\]\\[?&<>.,A-Za-z_0-9]*[ \t]+)+[A-Za-z_][A-Za-z_0-9]*[ \t]*\\([^;]*)$",
            ),
            // A function, class or interface.
            (
                "kotlin",
                false,
                "^[ \t]*((?:[a-z]+[ \t]+)*(?:fun|class|interface)[ \t]+.*)$",
            ),
            // A heading.
            ("markdown", false, "^ {0,3}#{1,6}[ \t].*"),
            // A class or function, or a section.
            (
                "matlab",
                false,
                "^[[:space:]]*((?:classdef|function)[[:space:]].*)$|^(?:%%%?|##)[[:space:]].*$",
            ),
            // A method, a C function, or a class or protocol, not a statement that looks like one.
            (
                "objc",
                false,
                "!^[ \t]*(?:do|for|if|else|return|switch|while)\n\
                 ^[ \t]*([-+][ \t]*\\([ \t]*[A-Za-z_][A-Za-z_0-9* \t]*\\)[ \t]*[A-Za-z_].*)$\n\
                 ^[ \t]*((?:[A-Za-z_][A-Za-z_0-9]*[ \t]+)+[A-Za-z_][A-Za-z_0-9]*[ \t]*\\([^;]*)$\n\
                 ^(@(?:implementation|interface|protocol)[ \t].*)$",
            ),
            // A routine or a unit's section, or a class or record type.
            (
                "pascal",
                false,
                "^((?:(?:class[ \t]+)?(?:procedure|function)|constructor|destructor|interface|implementation|initialization|finalization)[ \t]*.*)$\n\
                 ^(.*=[ \t]*(?:class|record).*)$",
            ),
            // A package, a sub (its prototype, when it has one, as in git), a special block, or POD.
            (
                "perl",
                false,
                "^package .*\n\
                 ^sub [[:alnum:]_':]+[ \t]*(\\([^)]*\\)[ \t]*)?(?::[^;#]*)?(?:\\{[ \t]*)?(?:#.*)?$\n\
                 ^(BEGIN|END|INIT|CHECK|UNITCHECK|AUTOLOAD|DESTROY)[ \t]*(?:\\{[ \t]*)?(?:#.*)?$\n\
                 ^=head[0-9] .*",
            ),
            // A function, or a class, enum, interface or trait.
            (
                "php",
                false,
                "^[\t ]*((?:(?:public|protected|private|static|abstract|final)[\t ]+)*function.*)$\n\
                 ^[\t ]*((?:(?:(?:final|abstract)[\t ]+)?class|enum|interface|trait).*)$",
            ),
            // A class or function.
            (
                "python",
                false,
                "^[ \t]*((?:class|(?:async[ \t]+)?def)[ \t].*)$",
            ),
            // A class, module or method.
            ("ruby", false, "^[ \t]*((?:class|module|def)[ \t].*)$"),
            // An item: a struct, enum, union, module, trait, function, impl or macro.
            (
                "rust",
                false,
                "^[\t ]*((?:pub(?:\\([^\\)]+\\))?[\t ]+)?(?:(?:async|const|unsafe|extern(?:[\t ]+\"[^\"]+\"))[\t ]+)?(?:struct|enum|union|mod|trait|fn|impl|macro_rules!)[< \t]+[^;]*)$",
            ),
            // A definition, library, module, struct or class form.
            (
                "scheme",
                false,
                "^[\t ]*(\\((?:(?:define|def(?:struct|syntax|class|method|rules|record|proto|alias)?)[-*/ \t]|(?:library|module|struct|class)[*+ \t]).*)$",
            ),
            // A part, chapter or section.
            ("tex", false, "^(\\\\(?:(?:sub)*section|chapter|part)\\*?\\{.*)$"),
];

/// nit's own patterns for git's built-in drivers, by name ([`OWN_PATTERNS`]).
fn builtin(name: &str) -> Option<Arc<Func>> {
    static OWN: LazyLock<HashMap<&'static str, Arc<Func>>> = LazyLock::new(|| {
        OWN_PATTERNS
            .into_iter()
            .filter_map(|(name, any_case, source)| {
                Some((name, Arc::new(Func::patterns_cased(source, any_case)?)))
            })
            .collect()
    });
    if let Some(func) = OWN.get(name) {
        return Some(Arc::clone(func));
    }
    // A driver git doesn't know, with nothing in your config, labels hunks as no driver does.
    (!BUILTIN.contains(&name)).then(|| Arc::clone(&DEFAULT))
}

/// Modes nit writes a file of: a file, an executable, a symbolic link.
const MODES: [&str; 3] = ["100644", "100755", "120000"];

/// git looks this far into a file for a NUL byte to call it binary.
const BINARY_PEEK: usize = 8000;

/// The id git writes for nothing: no file before, or after.
fn is_none(id: &str) -> bool {
    id.bytes().all(|b| b == b'0')
}

/// A name git writes as it is, with `core.quotePath` off: no quote, backslash or control byte.
fn plain(name: &str) -> bool {
    !name
        .bytes()
        .any(|b| b == b'"' || b == b'\\' || b < 0x20 || b == 0x7f)
}

/// One file's part of the patch and the start of the file after, or `None` where git must write it.
fn part(
    r: &gix::Repository,
    how: &How,
    e: &Entry<'_>,
    drivers: &Drivers,
) -> Option<(Vec<u8>, Option<Head>)> {
    let mut head = None;
    let out = written(r, how, e, drivers, &mut head)?;
    Some((out, head))
}

fn written(
    r: &gix::Repository,
    how: &How,
    e: &Entry<'_>,
    drivers: &Drivers,
    head: &mut Option<Head>,
) -> Option<Vec<u8>> {
    let (added, deleted) = (e.status == b'A', e.status == b'D');
    if !matches!(e.status, b'M' | b'A' | b'D' | b'R')
        || !plain(e.from)
        || !plain(e.to)
        || (!added && !MODES.contains(&e.old_mode))
        || (!deleted && !MODES.contains(&e.new_mode))
        || (!added && !deleted && e.old_mode != e.new_mode)
        // A file of the working tree git hasn't stored: git reads it.
        || (!added && is_none(e.old))
        || (!deleted && is_none(e.new))
    {
        return None;
    }
    let func_old = how.func(drivers.get(e.from).map(String::as_str))?;
    let func_new = how.func(drivers.get(e.to).map(String::as_str))?;
    let blob = |id: &str| -> Option<Vec<u8>> {
        let id = gix::ObjectId::from_hex(id.as_bytes()).ok()?;
        Some(r.find_blob(id).ok()?.take_data())
    };
    let before = if added { Vec::new() } else { blob(e.old)? };
    let after = if deleted { Vec::new() } else { blob(e.new)? };
    if !deleted {
        *head = Some((
            e.to.to_owned(),
            after[..after.len().min(HEAD_BYTES)].to_vec(),
        ));
    }

    let mut out = Vec::with_capacity(before.len().max(after.len()) / 4 + 128);
    let line = |out: &mut Vec<u8>, text: &str| {
        out.extend_from_slice(text.as_bytes());
        out.push(b'\n');
    };
    line(&mut out, &format!("diff --git a/{} b/{}", e.from, e.to));
    if e.status == b'R' {
        let score = e.score.trim_start_matches('0');
        line(
            &mut out,
            &format!(
                "similarity index {}%",
                if score.is_empty() { "0" } else { score }
            ),
        );
        line(&mut out, &format!("rename from {}", e.from));
        line(&mut out, &format!("rename to {}", e.to));
        if e.old == e.new {
            return Some(out);
        }
    }
    if added {
        line(&mut out, &format!("new file mode {}", e.new_mode));
    } else if deleted {
        line(&mut out, &format!("deleted file mode {}", e.old_mode));
    }
    if e.old_short.is_empty() || e.new_short.is_empty() {
        return None;
    }
    let ids = format!("index {}..{}", e.old_short, e.new_short);
    if added || deleted {
        line(&mut out, &ids);
    } else {
        line(&mut out, &format!("{ids} {}", e.old_mode));
    }
    let a = if added {
        "/dev/null".to_owned()
    } else {
        format!("a/{}", e.from)
    };
    let b = if deleted {
        "/dev/null".to_owned()
    } else {
        format!("b/{}", e.to)
    };
    // The file before's driver names the hunks, as in git; the one after's when it has none.
    let func = if added || !matches!(*func_old, Func::Patterns(_)) {
        &func_new
    } else {
        &func_old
    };
    let binary = is_binary(&before, &func_old) || is_binary(&after, &func_new);
    lines(&mut out, how, [&a, &b], [&before, &after], binary, func);
    Some(out)
}

/// Text git calls binary: a driver's word, or a NUL byte near its start.
fn is_binary(bytes: &[u8], func: &Func) -> bool {
    matches!(func, Func::Binary) || bytes[..bytes.len().min(BINARY_PEEK)].contains(&0)
}

/// A part's lines below its `index` line: the two names and the hunks between `texts`, or the
/// one line that says they differ when either is `binary`.
fn lines(
    out: &mut Vec<u8>,
    how: &How,
    [a, b]: [&str; 2],
    [before, after]: [&[u8]; 2],
    binary: bool,
    func: &Func,
) {
    let mut line = |text: &str| {
        out.extend_from_slice(text.as_bytes());
        out.push(b'\n');
    };
    if binary {
        line(&format!("Binary files {a} and {b} differ"));
        return;
    }
    // An empty file added or deleted has no lines to show, and git writes no `---`/`+++`.
    if before.is_empty() && after.is_empty() {
        return;
    }
    line(&format!("--- {a}"));
    line(&format!("+++ {b}"));
    hunks(before, after, how, func, out);
}

/// Attributes that make git change a new file before it hashes it: nit leaves such a file to git.
/// (`text` and `eol` only turn line ends, so a file without a carriage return is as it is.)
const CONVERTS: [&str; 3] = ["filter", "working-tree-encoding", "ident"];

/// The attributes of a new file that [`write_added`] reads.
pub(crate) const ADDED_ATTRIBUTES: [&str; 6] = [
    "diff",
    "filter",
    "working-tree-encoding",
    "ident",
    "text",
    "eol",
];

/// Each new file's part, as `git diff --no-index -- /dev/null <path>` writes it with nit's
/// options ([`crate::git::PATCH`]), from the file on disk and its `attributes` (those of
/// [`ADDED_ATTRIBUTES`] .gitattributes sets). `None` where git must write it: a name git quotes,
/// what isn't a file or a link, a file git would convert before hashing it, or one past
/// `core.bigFileThreshold`. Run on every core: call it off the async threads.
pub(crate) fn write_added(
    root: &Path,
    how: &How,
    files: &[(String, HashMap<String, String>)],
) -> Vec<Option<Vec<u8>>> {
    let Some(width) = crate::git::repo(root).as_ref().and_then(abbrev_width) else {
        return vec![None; files.len()];
    };
    files
        .par_iter()
        .map(|(path, attributes)| {
            crate::git::with_repo(root, |r| added(r, root, how, width, path, attributes))
        })
        .collect()
}

fn added(
    r: &gix::Repository,
    root: &Path,
    how: &How,
    width: usize,
    path: &str,
    attributes: &HashMap<String, String>,
) -> Option<Vec<u8>> {
    if !plain(path) || path.ends_with('/') {
        return None;
    }
    let file = root.join(path);
    let meta = std::fs::symlink_metadata(&file).ok()?;
    let (mode, bytes) = if meta.file_type().is_symlink() {
        let target = std::fs::read_link(&file).ok()?;
        ("120000", target.into_os_string().into_encoded_bytes())
    } else if meta.is_file() {
        if meta.len() > how.big {
            return None;
        }
        // git keeps the owner's execute bit, whatever core.fileMode says.
        let mode = if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o100 == 0 {
            "100644"
        } else {
            "100755"
        };
        (mode, std::fs::read(&file).ok()?)
    } else {
        return None;
    };
    let set = |name: &str| attributes.get(name).is_some_and(|v| v != "unset");
    let line_ends = how.crlf || set("text") || set("eol");
    if CONVERTS.iter().any(|name| set(name)) || (line_ends && bytes.contains(&b'\r')) {
        return None;
    }
    // Nothing is above a new file's one hunk to name it, so a driver only says whether it's text.
    let driver = how.func(attributes.get("diff").map(String::as_str));
    let binary = matches!(driver.as_deref(), Some(Func::Binary)) || is_binary(&bytes, &DEFAULT);
    let id = gix::objs::compute_hash(r.object_hash(), gix::objs::Kind::Blob, &bytes).ok()?;
    let none = gix::ObjectId::null(r.object_hash());
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 16 + 128);
    let header = format!(
        "diff --git a/{path} b/{path}\nnew file mode {mode}\nindex {}..{}\n",
        short(r, &none, width)?,
        short(r, &id, width)?,
    );
    out.extend_from_slice(header.as_bytes());
    let b = format!("b/{path}");
    lines(
        &mut out,
        how,
        ["/dev/null", &b],
        [&[], &bytes],
        binary,
        &DEFAULT,
    );
    Some(out)
}

/// How many hex digits git abbreviates an id to at least (`core.abbrev`, by default from the
/// number of packed objects), or `None` for a setting nit doesn't read.
fn abbrev_width(r: &gix::Repository) -> Option<usize> {
    let full = r.object_hash().len_in_hex();
    let config = r.config_snapshot();
    let Some(set) = config.string("core.abbrev") else {
        return Some(auto_width(r));
    };
    match set.to_str_lossy().to_ascii_lowercase().as_str() {
        "auto" => Some(auto_width(r)),
        "false" | "no" | "off" => Some(full),
        n => n.parse::<usize>().ok().filter(|n| (4..=full).contains(n)),
    }
}

/// git's width for the number of objects it has packed: half the bits of the count, at least 7.
fn auto_width(r: &gix::Repository) -> usize {
    let count = r.objects.packed_object_count().unwrap_or(0);
    let bits = 64 - count.leading_zeros() as usize;
    bits.div_ceil(2).max(7)
}

/// `id` as git abbreviates it: `width` digits, more while another object starts with them.
fn short(r: &gix::Repository, id: &gix::oid, width: usize) -> Option<String> {
    let full = id.kind().len_in_hex();
    let mut len = width;
    while len < full {
        let prefix = gix::hash::Prefix::new(id, len).ok()?;
        match r.objects.lookup_prefix(prefix, None).ok()? {
            None => break,
            Some(Ok(found)) if found == id => break,
            Some(_) => len += 1,
        }
    }
    Some(id.to_hex_with_len(len).to_string())
}

/// The hunks between two texts, as git writes them.
fn hunks(before: &[u8], after: &[u8], how: &How, func: &Func, out: &mut Vec<u8>) {
    let old: Vec<&[u8]> = before.lines_with_terminator().collect();
    let new: Vec<&[u8]> = after.lines_with_terminator().collect();
    let input = InternedInput::new(
        imara_diff::sources::byte_lines(before),
        imara_diff::sources::byte_lines(after),
    );
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    let changes: Vec<imara_diff::Hunk> = diff.hunks().collect();
    let (c, old_len) = (how.context, u32::try_from(old.len()).unwrap_or(u32::MAX));
    let print = |out: &mut Vec<u8>, sign: u8, l: &[u8]| {
        out.push(sign);
        out.extend_from_slice(l);
        if !l.ends_with(b"\n") {
            out.extend_from_slice(b"\n\\ No newline at end of file\n");
        }
    };
    // Where the last search for a function's line stopped, and what it found.
    let (mut searched, mut named): (usize, Option<&[u8]>) = (0, None);
    let mut i = 0;
    while i < changes.len() {
        let first = i;
        while i + 1 < changes.len()
            && changes[i + 1].before.start - changes[i].before.end <= 2 * c + how.between
        {
            i += 1;
        }
        let (f, l) = (&changes[first], &changes[i]);
        let lead = f.before.start.min(c);
        let trail = (old_len - l.before.end).min(c);
        let (o0, o1) = (f.before.start - lead, l.before.end + trail);
        let (n0, n1) = (f.after.start - lead, l.after.end + trail);
        // The nearest line above the hunk that names a function, as far up as the last search.
        let top = o0 as usize;
        if let Some(found) = (searched..top).rev().find_map(|k| func.name(old[k])) {
            named = Some(found);
        }
        searched = top;
        out.extend_from_slice(
            format!("@@ -{} +{} @@", range(o0, o1 - o0), range(n0, n1 - n0)).as_bytes(),
        );
        if let Some(name) = named.filter(|n| !n.is_empty()) {
            out.push(b' ');
            out.extend_from_slice(name);
        }
        out.push(b'\n');
        let mut at = o0;
        for h in &changes[first..=i] {
            for k in at..h.before.start {
                print(out, b' ', old[k as usize]);
            }
            for k in h.before.clone() {
                print(out, b'-', old[k as usize]);
            }
            for k in h.after.clone() {
                print(out, b'+', new[k as usize]);
            }
            at = h.before.end;
        }
        for k in at..o1 {
            print(out, b' ', old[k as usize]);
        }
        i += 1;
    }
}

/// A hunk's range as git writes it: `start,len`, just `start` for one line, and for no lines the
/// line before.
fn range(start: u32, len: u32) -> String {
    let first = if len == 0 { start } else { start + 1 };
    if len == 1 {
        first.to_string()
    } else {
        format!("{first},{len}")
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::git::tests::{git, repo};
    use crate::git::{run, tracked_patch, PATCH};

    /// git's own patch of the tracked files against `base`, and nit's, by each file's first line.
    async fn both(root: &Path, base: &str) -> (Vec<u8>, Vec<u8>) {
        let mut args: Vec<&str> = PATCH.to_vec();
        args.extend(["-M", base]);
        let gits = run(root, &args).await.unwrap().stdout;
        (gits, tracked_patch(root, &args).await)
    }

    fn write_all(root: &Path, files: &[(&str, &[u8])]) {
        for (path, bytes) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
    }

    fn numbered(n: usize, word: &str) -> String {
        (0..n).fold(String::new(), |mut text, i| {
            let _ = writeln!(text, "{word} line {i}");
            text
        })
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one repository with every kind of change"
    )]
    async fn nits_patch_is_gits_byte_for_byte_for_every_kind_of_change() {
        let dir = repo();
        let root = dir.path();
        let c_before = "#include <stdio.h>\n\nstatic int one(void)\n{\n\tint x = 1;\nout:\n\treturn x;\n}\n\nint two(int a)\n{\n\ta += 1;\n\ta += 2;\n\ta += 3;\n\ta += 4;\n\ta += 5;\n\ta += 6;\n\ta += 7;\n\ta += 8;\n\treturn a;\n}\n";
        let c_after = c_before
            .replace("\tint x = 1;\nout:", "\tint x = 2;\nout:")
            .replace("a += 7;", "a += 70;");
        let long = format!("{}\n\tbody\n", "a".repeat(120));
        write_all(
            root,
            &[
                (
                    ".gitattributes",
                    b"*.c diff=cpp\n*.rs diff=basic\n*.ini diff=ini\n*.png -diff\n",
                ),
                ("code.c", c_before.as_bytes()),
                ("plain.txt", numbered(40, "plain").as_bytes()),
                ("gone.txt", b"bye\n"),
                ("gone-empty.txt", b""),
                ("moved.txt", numbered(20, "moved").as_bytes()),
                ("big.txt", numbered(60, "big").as_bytes()),
                ("bin.dat", b"\x00\x01\x02 one\n"),
                ("noeol.txt", b"first\nlast"),
                ("crlf.txt", b"one\r\ntwo\r\nthree\r\n"),
                ("script.sh", b"echo hi\n"),
                ("with space.txt", b"spaced\n"),
                ("\u{fc}n\u{ef}code.txt", b"letters\n"),
                ("q\"uote.txt", b"quoted\n"),
                ("lib.rs", b"fn main() {\n    let x = 1;\n}\n"),
                ("conf.ini", b"[one]\na = 1\nb = 2\nc = 3\nd = 4\n"),
                ("pic.png", b"not really a picture\n"),
                ("long.txt", long.as_bytes()),
                ("unstaged.txt", b"before\n"),
                ("staged.txt", b"before\n"),
                ("dir/deep/file.txt", numbered(10, "deep").as_bytes()),
            ],
        );
        std::os::unix::fs::symlink("plain.txt", root.join("link")).unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "base"]);
        git(root, &["config", "diff.ini.xfuncname", "^\\[.*\\]$"]);
        // A basic regular expression: git reads it, so git writes the file.
        git(root, &["config", "diff.basic.funcname", "^fn"]);
        git(root, &["checkout", "-q", "-b", "work"]);

        let mut plain = numbered(40, "plain");
        plain = plain
            .replace("plain line 5\n", "plain line five\n")
            .replace("plain line 30\n", "");
        write_all(
            root,
            &[
                ("code.c", c_after.as_bytes()),
                ("plain.txt", plain.as_bytes()),
                ("new.txt", b"hello\nworld\n"),
                ("new-empty.txt", b""),
                (
                    "big2.txt",
                    numbered(60, "big")
                        .replace("big line 7\n", "big line seven\n")
                        .as_bytes(),
                ),
                ("bin.dat", b"\x00\x01\x02 two\n"),
                ("noeol.txt", b"first\nlast changed"),
                ("crlf.txt", b"one\r\n2\r\nthree\r\n"),
                ("with space.txt", b"spaced out\n"),
                ("\u{fc}n\u{ef}code.txt", b"letters too\n"),
                ("q\"uote.txt", b"quoted too\n"),
                ("lib.rs", b"fn main() {\n    let x = 2;\n}\n"),
                ("conf.ini", b"[one]\na = 1\nb = 2\nc = 3\nd = 40\n"),
                ("pic.png", b"still not a picture\n"),
                (
                    "long.txt",
                    format!("{}\n\tbody changed\n", "a".repeat(120)).as_bytes(),
                ),
                (
                    "dir/deep/file.txt",
                    numbered(10, "deep").replace("deep line 9\n", "").as_bytes(),
                ),
            ],
        );
        std::fs::remove_file(root.join("big.txt")).unwrap();
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        std::fs::remove_file(root.join("gone-empty.txt")).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        std::fs::rename(root.join("moved.txt"), root.join("elsewhere/moved.txt")).unwrap();
        std::fs::remove_file(root.join("link")).unwrap();
        std::os::unix::fs::symlink("new.txt", root.join("link")).unwrap();
        std::fs::set_permissions(
            root.join("script.sh"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "work"]);
        // Changes of the working tree's own: one staged, one not.
        std::fs::write(root.join("staged.txt"), "after\n").unwrap();
        git(root, &["add", "staged.txt"]);
        std::fs::write(root.join("unstaged.txt"), "after\n").unwrap();

        let (gits, nits) = both(root, "main").await;
        assert_eq!(
            String::from_utf8_lossy(&nits),
            String::from_utf8_lossy(&gits)
        );

        // And most of it was written here: git wrote only what nit leaves to it.
        let raw = run(
            root,
            [
                "diff",
                "--no-ext-diff",
                "--raw",
                "-z",
                "-M",
                "--no-abbrev",
                "main",
            ],
        )
        .await
        .unwrap()
        .stdout;
        let entries = listed(&raw).unwrap();
        let paths: Vec<String> = entries.iter().map(|e| e.to.to_owned()).collect();
        let drivers: Drivers = crate::categories::check_attr(root, &paths, &["diff"])
            .await
            .into_iter()
            .filter_map(|(p, mut a)| Some((p, a.remove("diff")?)))
            .collect();
        let short = run(root, ["diff", "--no-ext-diff", "--raw", "-z", "-M", "main"])
            .await
            .unwrap()
            .stdout;
        let (owned_root, owned_raw) = (root.to_owned(), raw.clone());
        let parts = tokio::task::spawn_blocking(move || {
            let mut entries = listed(&owned_raw).unwrap();
            abbreviated(&mut entries, &short).unwrap();
            write(&owned_root, &entries, &drivers)
        })
        .await
        .unwrap();
        let mut by_git: Vec<&str> = entries
            .iter()
            .zip(&parts)
            .filter(|(_, p)| p.is_none())
            .map(|(e, _)| e.to)
            .collect();
        by_git.sort_unstable();
        // A driver whose pattern only git reads, a name git quotes, a mode change, and a file only
        // the working tree has; a staged file is in git's objects, so nit writes it.
        assert_eq!(
            by_git,
            ["lib.rs", "q\"uote.txt", "script.sh", "unstaged.txt"]
        );
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one range and the checkout's edits on top"
    )]
    async fn the_checkouts_edits_join_the_range_as_git_lists_them_against_the_working_tree() {
        let dir = repo();
        let root = dir.path();
        write_all(
            root,
            &[
                ("big.txt", numbered(60, "big").as_bytes()),
                ("big1.txt", b"between the rename's two names\n"),
                ("edited.txt", numbered(20, "edited").as_bytes()),
                ("kept.txt", b"kept\n"),
                ("staged.txt", b"staged\n"),
                ("gone.txt", b"bye\n"),
            ],
        );
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "base"]);
        git(root, &["checkout", "-q", "-b", "work"]);
        std::fs::remove_file(root.join("big.txt")).unwrap();
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        write_all(
            root,
            &[
                (
                    "big2.txt",
                    numbered(60, "big")
                        .replace("big line 7\n", "big line seven\n")
                        .as_bytes(),
                ),
                (
                    "edited.txt",
                    numbered(20, "edited")
                        .replace("edited line 3\n", "")
                        .as_bytes(),
                ),
                ("new.txt", b"new\n"),
            ],
        );
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "work"]);
        // Edits in the checkout only: one between the rename's names, one the range changed too,
        // one it didn't, and a staged one.
        write_all(
            root,
            &[
                ("big1.txt", b"edited in the checkout\n"),
                (
                    "edited.txt",
                    numbered(20, "edited")
                        .replace("edited line 3\n", "")
                        .replace("edited line 15\n", "line fifteen\n")
                        .as_bytes(),
                ),
                ("kept.txt", b"kept, then edited\n"),
                ("staged.txt", b"staged, then edited\n"),
            ],
        );
        git(root, &["add", "staged.txt"]);

        let listing = |compared: &'static [&'static str]| async move {
            let mut asked = vec!["diff", "--no-ext-diff", "--raw", "-z", "-M"];
            asked.extend(compared);
            run(root, asked).await.unwrap().stdout
        };
        let own = run(
            root,
            [
                "diff",
                "--no-ext-diff",
                "--raw",
                "-z",
                "--no-abbrev",
                "HEAD",
            ],
        )
        .await
        .unwrap()
        .stdout;
        let (full, short) = (
            listing(&["--no-abbrev", "main", "HEAD"]).await,
            listing(&["main", "HEAD"]).await,
        );
        let (joined, _) = with_checkout(&full, &short, &own).expect("git reads the checkout once");
        let paths = |raw: &[u8]| -> Vec<String> {
            listed(raw)
                .unwrap()
                .iter()
                .map(|e| format!("{}{} {} {}", char::from(e.status), e.score, e.from, e.to))
                .collect()
        };
        assert_eq!(
            paths(&joined),
            paths(&listing(&["--no-abbrev", "main"]).await)
        );
        let (gits, nits) = both(root, "main").await;
        assert!(
            gits == nits,
            "nit:\n{}\ngit:\n{}",
            String::from_utf8_lossy(&nits),
            String::from_utf8_lossy(&gits)
        );

        // A checkout that deletes a file, or edits one the range renamed, is listed by git: renames
        // could pair otherwise.
        std::fs::remove_file(root.join("kept.txt")).unwrap();
        let own = run(
            root,
            [
                "diff",
                "--no-ext-diff",
                "--raw",
                "-z",
                "--no-abbrev",
                "HEAD",
            ],
        )
        .await
        .unwrap()
        .stdout;
        assert!(with_checkout(&full, &short, &own).is_none());
        git(root, &["checkout", "-q", "--", "kept.txt"]);
        write_all(root, &[("big2.txt", b"rewritten\n")]);
        let own = run(
            root,
            [
                "diff",
                "--no-ext-diff",
                "--raw",
                "-z",
                "--no-abbrev",
                "HEAD",
            ],
        )
        .await
        .unwrap()
        .stdout;
        assert!(with_checkout(&full, &short, &own).is_none());
        let (gits, nits) = both(root, "main").await;
        assert!(gits == nits);
    }

    #[tokio::test]
    async fn each_file_written_when_asked_for_is_gits_part_and_its_list_row_is_gits() {
        let dir = repo();
        let root = dir.path();
        write_all(
            root,
            &[
                ("a.c", numbered(30, "a").as_bytes()),
                ("big.txt", numbered(60, "big").as_bytes()),
                ("gone.txt", b"bye\n"),
                ("spaced.txt", b"one two\n"),
                ("edited.txt", b"before\n"),
            ],
        );
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "base"]);
        git(root, &["checkout", "-q", "-b", "work"]);
        std::fs::remove_file(root.join("big.txt")).unwrap();
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        write_all(
            root,
            &[
                (
                    "a.c",
                    numbered(30, "a")
                        .replace("a line 4\n", "a line four\n")
                        .as_bytes(),
                ),
                (
                    "big2.txt",
                    numbered(60, "big").replace("big line 9\n", "").as_bytes(),
                ),
                ("spaced.txt", b"one  two\n"),
                ("new.txt", b"new\n"),
            ],
        );
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "work"]);
        // One file only the checkout has changed: git writes it.
        write_all(root, &[("edited.txt", b"after\n")]);

        let mut args: Vec<&str> = PATCH.to_vec();
        args.extend(["-M", "main"]);
        let gits = String::from_utf8(run(root, &args).await.unwrap().stdout).unwrap();
        let parts = crate::review_patch::parts_of(&gits);
        let files = crate::git::review_patch(root, "main", false).await;
        assert_eq!(files.files().len(), parts.len());
        // Asked for out of order, a few at a time, as a page asks.
        let at: Vec<usize> = (0..parts.len()).rev().collect();
        let written = files.parts(at.clone()).await;
        for (i, text) in at.into_iter().zip(written) {
            let (git, nit) = (&parts[i], &files.files()[i]);
            assert_eq!(text.as_deref(), Some(&gits[git.at.clone()]), "file {i}");
            assert_eq!(nit.head(), &gits[git.at.start..git.head], "file {i}");
            assert_eq!((nit.add(), nit.del()), (git.add, git.del), "file {i}");
        }
        let spaced = files
            .files()
            .iter()
            .position(|f| f.head().contains("spaced.txt"));
        assert!(files.files()[spaced.unwrap()].spacing_only());
        assert_eq!(files.whole().await.as_str(), gits);

        // The same files read again have the same fingerprint, and another once a file changes.
        let again = crate::git::review_patch(root, "main", false).await;
        assert_eq!(again.rev(), files.rev());
        write_all(root, &[("edited.txt", b"after, again\n")]);
        let edited = crate::git::review_patch(root, "main", false).await;
        assert_ne!(edited.rev(), files.rev());
        git(root, &["commit", "-qam", "edited"]);
        write_all(
            root,
            &[(
                "a.c",
                numbered(30, "a")
                    .replace("a line 5\n", "a line five\n")
                    .as_bytes(),
            )],
        );
        git(root, &["commit", "-qam", "a.c again"]);
        let committed = crate::git::review_patch(root, "main", false).await;
        assert_ne!(committed.rev(), edited.rev());

        // Read again with the rows of the last list: only a.c's part is written anew.
        let gits = String::from_utf8(run(root, &args).await.unwrap().stdout).unwrap();
        let parts = crate::review_patch::parts_of(&gits);
        let again = crate::git::review_patch(root, "main", false).await;
        assert_eq!(again.rev(), committed.rev());
        assert_eq!(again.whole().await.as_str(), gits);
        for (git, nit) in parts.iter().zip(again.files()) {
            assert_eq!(nit.head(), &gits[git.at.start..git.head]);
            assert_eq!((nit.add(), nit.del()), (git.add, git.del));
        }
    }

    /// The untracked files of `root` nit leaves to git, each other one's part asserted to be
    /// git's own.
    async fn left_to_git(root: &Path) -> Vec<String> {
        let listed = run(root, ["ls-files", "-z", "--others", "--exclude-standard"])
            .await
            .unwrap()
            .stdout;
        let files: Vec<String> = String::from_utf8_lossy(&listed)
            .split('\0')
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
            .collect();
        let mut attributes = crate::categories::check_attr(root, &files, &ADDED_ATTRIBUTES).await;
        let asked: Vec<(String, HashMap<String, String>)> = files
            .iter()
            .map(|f| (f.clone(), attributes.remove(f).unwrap_or_default()))
            .collect();
        let how = how(root).unwrap();
        let parts = write_added(root, &how, &asked);
        let mut by_git = Vec::new();
        for (file, part) in files.iter().zip(parts) {
            let mut args: Vec<&str> = PATCH.to_vec();
            args.extend(["--no-index", "--", "/dev/null", file]);
            let gits = run(root, &args).await.unwrap().stdout;
            match part {
                Some(nits) => assert_eq!(
                    String::from_utf8_lossy(&nits),
                    String::from_utf8_lossy(&gits),
                    "{file}"
                ),
                None => by_git.push(file.clone()),
            }
        }
        by_git.sort_unstable();
        by_git
    }

    /// The untracked files of a repository of your own against git's: `NIT_ORACLE_NEW=<repo>`.
    #[tokio::test]
    #[ignore = "needs a repository: NIT_ORACLE_NEW=<repo>"]
    async fn new_files_are_gits_on_a_repository_of_yours() {
        let root = std::env::var("NIT_ORACLE_NEW").unwrap();
        let t = std::time::Instant::now();
        let left = left_to_git(Path::new(&root)).await;
        println!("{:.1?}; left to git: {left:?}", t.elapsed());
        let t = std::time::Instant::now();
        let _ = how(Path::new(&root));
        println!("config read in {:.1?}", t.elapsed());
    }

    /// Each built-in driver, a line it names, and lines it names and doesn't.
    const SAMPLES: [(&str, &str, &[&str]); 26] = [
        (
            "ada",
            "procedure Top is",
            &[
                "package Body_Of is",
                "   FUNCTION Twice (X : Integer) return Integer is",
                "with Ada.Text_IO;",
                "procedure Copy is new Generic_Copy;",
                "   task type Worker;",
                "x := 1;",
            ],
        ),
        (
            "bash",
            "top() {",
            &[
                "build() {",
                "function deploy {",
                "  cleanup ()",
                "function name",
                "say() { echo \"$1\"; }",
                "echo done",
            ],
        ),
        (
            "bibtex",
            "@book{top,",
            &[
                "@article{knuth1984,",
                "  title = {x},",
                "see @misc{ref, x}",
                "@Online {key",
            ],
        ),
        (
            "cpp",
            "int top()",
            &[
                "static int helper(void)",
                "out:",
                "  label: // why",
                "::global()",
                "\tx++;",
            ],
        ),
        (
            "csharp",
            "namespace Top",
            &[
                "public static void Main(string[] args)",
                "    public int Count { get; set; }",
                "if (x) Run();",
                "internal sealed class Store",
                "List<int> Make<T>(T a)",
                "return value;",
            ],
        ),
        (
            "css",
            "top {",
            &[
                ".card:hover {",
                "  color: red;",
                "@media (max-width: 1px) {",
                "DIV > P {",
                "a:",
            ],
        ),
        (
            "dts",
            "/ {",
            &[
                "\tcpus {",
                "\tstatus = \"okay\";",
                "&uart0 {",
                "label: node@0 {",
            ],
        ),
        (
            "elixir",
            "defmodule Top do",
            &[
                "  def run(x) do",
                "  defp hidden, do: 1",
                "  test \"works\" do",
                "  x = 1",
            ],
        ),
        (
            "fortran",
            "      subroutine top",
            &[
                "      SUBROUTINE SOLVE(A, N)",
                "C     a comment",
                "      real function area(r)",
                "      end subroutine solve",
                "      module procedure x",
                "      x = 1",
            ],
        ),
        (
            "fountain",
            "INT. TOP - DAY",
            &[
                "EXT. STREET - NIGHT",
                ".FLASHBACK",
                "..not a heading",
                "int. kitchen",
                "JOHN",
            ],
        ),
        (
            "golang",
            "func top() {",
            &[
                "func (s *Server) Serve(l net.Listener) error {",
                "type Config struct {",
                "type ID int",
                "\treturn nil",
            ],
        ),
        (
            "html",
            "<h1>Top</h1>",
            &[
                "<h2 class=\"x\">Install</h2>",
                "<H3>Use</H3>",
                "<h7>no</h7>",
                "<p>text</p>",
            ],
        ),
        (
            "ini",
            "[top]",
            &["[core]", "\t[remote \"origin\"]", "key = value", "[]"],
        ),
        (
            "java",
            "class Top {",
            &[
                "    public static void main(String[] args) {",
                "    for (int i = 0; i < n; i++) {",
                "public enum Color {",
                "    format(x);",
                "    Map<String, List<Integer>> index(int n) {",
            ],
        ),
        (
            "kotlin",
            "fun top() {",
            &[
                "    private fun helper(x: Int): Int {",
                "data class Point(val x: Int)",
                "interface Shape",
                "    val x = 1",
            ],
        ),
        (
            "markdown",
            "# Top",
            &[
                "## Install",
                "    # not a heading",
                "####### seven",
                "#nospace",
                "Text",
            ],
        ),
        (
            "matlab",
            "function top",
            &[
                "function y = twice(x)",
                "classdef Shape",
                "%% Section",
                "## Octave section",
                "x = 1;",
            ],
        ),
        (
            "objc",
            "@interface Top",
            &[
                "- (void)viewDidLoad {",
                "+ (instancetype)shared",
                "@implementation Store",
                "static int count(void)",
                "if (x) {",
                "return;",
            ],
        ),
        (
            "pascal",
            "procedure Top;",
            &[
                "function Area(R: Real): Real;",
                "constructor TShape.Create;",
                "TShape = class(TObject)",
                "implementation",
                "  x := 1;",
            ],
        ),
        (
            "perl",
            "package Top;",
            &[
                "sub run {",
                "sub with_proto ($$) {",
                "sub later;",
                "BEGIN {",
                "=head1 NAME",
                "my $x = 1;",
            ],
        ),
        (
            "php",
            "function top() {",
            &[
                "    public static function make(): self",
                "final class Store",
                "trait Logs",
                "    $x = 1;",
            ],
        ),
        (
            "python",
            "def top():",
            &[
                "class Store:",
                "    async def fetch(self):",
                "    def helper(x):",
                "definitely = 1",
                "    return x",
            ],
        ),
        (
            "ruby",
            "def top",
            &[
                "class Store < Base",
                "  module Helpers",
                "  def run(x)",
                "  x = 1",
            ],
        ),
        (
            "rust",
            "fn top() {",
            &[
                "pub(crate) async fn fetch(&self) -> Result<()> {",
                "impl<T> Store<T> {",
                "pub struct Row;",
                "macro_rules! twice {",
                "extern \"C\" fn cb() {",
                "    let x = 1;",
            ],
        ),
        (
            "scheme",
            "(define top",
            &[
                "(define (square x)",
                "(define-syntax swap!",
                "(library (mine)",
                "(let ((x 1))",
                "  (+ x 1)",
            ],
        ),
        (
            "tex",
            "\\section{Top}",
            &[
                "\\subsection{Install}",
                "\\chapter*{Preface}",
                "\\paragraph{Not}",
                "\\subsubsection{Deep}",
            ],
        ),
    ];

    /// After a restart a review's files are listed from the rows kept on disk: the same patch,
    /// byte for byte, with no file written again.
    #[tokio::test]
    async fn after_a_restart_the_list_is_read_from_disk_not_written_again() {
        let kept = tempfile::tempdir().unwrap();
        crate::kept::keep_now(&kept.path().join("parts.redb"));
        let dir = repo();
        let root = dir.path();
        let files: Vec<(String, String)> = (0..40)
            .map(|i| (format!("f{i}.txt"), numbered(20, &format!("f{i}"))))
            .collect();
        let as_bytes = |files: &[(String, String)]| -> Vec<(String, Vec<u8>)> {
            files
                .iter()
                .map(|(p, t)| (p.clone(), t.clone().into_bytes()))
                .collect()
        };
        for (path, text) in as_bytes(&files) {
            write_all(root, &[(&path, &text)]);
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "base"]);
        git(root, &["checkout", "-q", "-b", "work"]);
        for (path, text) in &files {
            write_all(
                root,
                &[(path, text.replace(" line 7\n", " line seven\n").as_bytes())],
            );
        }
        git(root, &["commit", "-qam", "work"]);
        let mut args: Vec<&str> = PATCH.to_vec();
        args.extend(["-M", "main"]);
        let gits = String::from_utf8(run(root, &args).await.unwrap().stdout).unwrap();

        let first = crate::git::review_patch(root, "main", false).await;
        assert_eq!(first.whole().await.as_str(), gits);
        assert_eq!(crate::git::tests::written(root), 40);
        crate::kept::flush();

        crate::git::tests::restart(root);
        let again = crate::git::review_patch(root, "main", false).await;
        assert_eq!(crate::git::tests::written(root), 40);
        assert_eq!(again.rev(), first.rev());
        assert_eq!(again.whole().await.as_str(), gits);
        for (part, nit) in crate::review_patch::parts_of(&gits)
            .iter()
            .zip(again.files())
        {
            assert_eq!(nit.head(), &gits[part.at.start..part.head]);
            assert_eq!((nit.add(), nit.del()), (part.add, part.del));
        }
    }

    /// A driver's settings are part of the way parts are written: rows and fingerprints kept
    /// from before a change to its patterns or to `binary` aren't used after it.
    #[test]
    fn a_change_to_a_drivers_settings_is_another_way_of_writing() {
        let dir = repo();
        let root = dir.path();
        let key = || how(root).unwrap().key();
        git(root, &["config", "diff.ini.xfuncname", "^\\[.*\\]$"]);
        let patterns = key();
        assert_eq!(key(), patterns);
        git(root, &["config", "diff.ini.xfuncname", "^\\[[a-z]+\\]$"]);
        let other = key();
        assert_ne!(other, patterns);
        git(root, &["config", "diff.ini.binary", "true"]);
        assert_ne!(key(), other);
    }

    /// Every built-in driver names hunks as git does: each sample line with a change right below
    /// it (no context), under a line the driver names.
    #[tokio::test]
    async fn each_built_in_drivers_function_lines_are_gits() {
        let samples = SAMPLES;
        let dir = repo();
        let root = dir.path();
        git(root, &["config", "diff.context", "0"]);
        let mut attributes = String::new();
        let text = |side: &str, top: &str, lines: &[&str]| {
            let mut out = String::new();
            for (i, line) in lines.iter().enumerate() {
                let _ = writeln!(out, "{top}\n{line}\n{side} {i}");
            }
            out
        };
        for (driver, top, lines) in &samples {
            let _ = writeln!(attributes, "probe.{driver} diff={driver}");
            std::fs::write(
                root.join(format!("probe.{driver}")),
                text("old", top, lines),
            )
            .unwrap();
        }
        std::fs::write(root.join(".gitattributes"), attributes).unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "old"]);
        for (driver, top, lines) in &samples {
            std::fs::write(
                root.join(format!("probe.{driver}")),
                text("new", top, lines),
            )
            .unwrap();
        }
        git(root, &["commit", "-q", "-am", "new"]);
        let how = how(root).unwrap();
        for (driver, _, _) in &samples {
            assert!(
                how.func(Some(driver)).is_some(),
                "nit has no pattern for {driver}"
            );
        }
        let (gits, nits) = both(root, "HEAD~1").await;
        assert_eq!(
            String::from_utf8_lossy(&nits),
            String::from_utf8_lossy(&gits)
        );
    }

    /// Each kind of new file is written as `git diff --no-index` writes it, and only what git
    /// would change before hashing, a name git quotes and a folder are left to git.
    #[tokio::test]
    async fn a_new_files_part_is_gits_byte_for_byte() {
        let dir = repo();
        let root = dir.path();
        write_all(
            root,
            &[
                (
                    ".gitattributes",
                    b"*.nodiff -diff\n*.py diff=python\n*.auto text=auto\n*.lfs filter=lfs\n",
                ),
                ("text.txt", b"a\nb\n"),
                ("no-newline.txt", b"x"),
                ("empty.txt", b""),
                ("image.bin", b"a\0b"),
                ("plain.nodiff", b"hello\n"),
                ("script.sh", b"#!/bin/sh\necho\n"),
                ("crlf.txt", b"a\r\nb\r\n"),
                ("unix.auto", b"a\nb\n"),
                ("dos.auto", b"a\r\nb\r\n"),
                ("big.lfs", b"oid\n"),
                ("naïve.txt", b"letters\n"),
                ("lib.py", b"def f():\n    pass\n"),
                ("dir/deep/file.txt", numbered(40, "deep").as_bytes()),
                ("q\"uote.txt", b"q\n"),
                ("nested/inner.txt", b"n\n"),
            ],
        );
        std::fs::set_permissions(
            root.join("script.sh"),
            std::os::unix::fs::PermissionsExt::from_mode(0o744),
        )
        .unwrap();
        std::os::unix::fs::symlink("text.txt", root.join("link")).unwrap();
        git(&root.join("nested"), &["init", "-q"]);

        let check = |config: &'static [&'static str]| async move {
            for c in config {
                let (key, value) = c.split_once('=').unwrap();
                git(root, &["config", key, value]);
            }
            left_to_git(root).await
        };
        let left = ["big.lfs", "dos.auto", "nested/", "q\"uote.txt"];
        assert_eq!(check(&[]).await, left);
        // Ids as long as your config asks, and line ends turned for every new file.
        assert_eq!(check(&["core.abbrev=12"]).await, left);
        let mut turned = check(&["core.autocrlf=input"]).await;
        turned.retain(|f| f != "crlf.txt");
        assert_eq!(turned, left);
    }

    /// A driver's function lines against git's, line by line: `NIT_DRIVER=<driver>` and
    /// `NIT_DRIVER_LINES=<file>`, one candidate a line, each under `NIT_DRIVER_ABOVE` (a line the
    /// driver names) and above a change of its own, so each hunk's name is the candidate's or the
    /// line above's. Lists the candidates git and nit name apart.
    #[tokio::test]
    #[ignore = "needs lines: NIT_DRIVER=<driver> NIT_DRIVER_LINES=<file>"]
    async fn a_drivers_function_lines_are_gits() {
        let driver = std::env::var("NIT_DRIVER").unwrap();
        let lines = std::fs::read(std::env::var("NIT_DRIVER_LINES").unwrap()).unwrap();
        let above = std::env::var("NIT_DRIVER_ABOVE").unwrap_or_default();
        let candidates: Vec<&[u8]> = lines
            .split(|b| *b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .filter(|l| !l.is_empty())
            .collect();
        let dir = repo();
        let root = dir.path();
        git(root, &["config", "diff.context", "0"]);
        std::fs::write(
            root.join(".gitattributes"),
            format!("probe diff={driver}\n"),
        )
        .unwrap();
        assert!(
            how(root).unwrap().func(Some(&driver)).is_some(),
            "nit has no pattern for {driver}"
        );
        let text = |side: &str| {
            let mut out = Vec::new();
            for (i, c) in candidates.iter().enumerate() {
                out.extend_from_slice(above.as_bytes());
                out.push(b'\n');
                out.extend_from_slice(c);
                out.extend_from_slice(format!("\n{side} {i}\n").as_bytes());
            }
            out
        };
        std::fs::write(root.join("probe"), text("old")).unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "old"]);
        std::fs::write(root.join("probe"), text("new")).unwrap();
        git(root, &["commit", "-q", "-am", "new"]);
        let (gits, nits) = both(root, "HEAD~1").await;
        let heads = |p: &[u8]| -> Vec<Vec<u8>> {
            p.lines()
                .filter(|l| l.starts_with(b"@@ "))
                .map(<[u8]>::to_vec)
                .collect()
        };
        let (g, n) = (heads(&gits), heads(&nits));
        assert_eq!(g.len(), candidates.len());
        assert_eq!(n.len(), candidates.len());
        let mut apart = 0;
        for (i, (g, n)) in g.iter().zip(&n).enumerate() {
            if g != n {
                apart += 1;
                if apart <= 40 {
                    println!(
                        "line {:?}\n  git {:?}\n  nit {:?}",
                        candidates[i].to_str_lossy(),
                        g.to_str_lossy(),
                        n.to_str_lossy()
                    );
                }
            }
        }
        let named = g.iter().filter(|h| !h.ends_with(b"@@")).count();
        println!(
            "{driver}: {} lines, {apart} apart; git names {named} hunks",
            candidates.len()
        );
        assert_eq!(apart, 0);
    }

    /// nit's patch against git's on a repository of your own: `NIT_ORACLE=<repo>:<base>`. Lists
    /// the files whose part differs and writes the first one's two parts beside each other.
    #[tokio::test]
    #[ignore = "needs a repository: NIT_ORACLE=<repo>:<base>"]
    async fn nits_patch_is_gits_on_a_repository_of_yours() {
        let spec = std::env::var("NIT_ORACLE").unwrap();
        let (root, base) = spec.rsplit_once(':').unwrap();
        let root = Path::new(root);
        let t = std::time::Instant::now();
        let mut args: Vec<&str> = PATCH.to_vec();
        args.extend(["-M", base]);
        let gits = run(root, &args).await.unwrap().stdout;
        let git_took = t.elapsed();
        let t = std::time::Instant::now();
        let split = crate::git::by_git(root, &args).await;
        let split_took = t.elapsed();
        let t = std::time::Instant::now();
        let nits = tracked_patch(root, &args).await;
        let nit_took = t.elapsed();
        assert_eq!(split.len(), gits.len());
        let split = |p: &[u8]| -> Vec<Vec<u8>> {
            let mut out: Vec<Vec<u8>> = Vec::new();
            for line in p.lines_with_terminator() {
                if line.starts_with(b"diff --git ") || out.is_empty() {
                    out.push(Vec::new());
                }
                out.last_mut().unwrap().extend_from_slice(line);
            }
            out
        };
        let (g, n) = (split(&gits), split(&nits));
        let differ: Vec<(&Vec<u8>, &Vec<u8>)> = g.iter().zip(&n).filter(|(a, b)| a != b).collect();
        println!(
            "git {git_took:.1?}, git split by folder {split_took:.1?}, nit {nit_took:.1?}; {} files git, {} nit, {} differ",
            g.len(),
            n.len(),
            differ.len()
        );
        for (a, _) in differ.iter().take(20) {
            println!("  {}", a.lines().next().unwrap_or_default().to_str_lossy());
        }
        let out = std::env::temp_dir().join("nit-oracle");
        let _ = std::fs::create_dir_all(&out);
        for (i, (a, b)) in differ.iter().enumerate() {
            std::fs::write(out.join(format!("{i}-git.txt")), a).unwrap();
            std::fs::write(out.join(format!("{i}-nit.txt")), b).unwrap();
        }
        assert!(differ.is_empty() && g.len() == n.len());
    }
}
