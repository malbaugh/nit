//! git: read in-process with gix where a read is frequent (a file at a commit, the origin, HEAD,
//! the review's patch, see [`crate::patch`]), and run as a child process for everything else:
//! the list of changed files and their renames, anything that changes the checkout or talks to a
//! remote.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, LazyLock};

use crate::patch::Owned;
use crate::review_patch::{Piece, ReviewPatch, Row, Writer};

use futures_util::StreamExt;
use sha1::{Digest, Sha1};
use tokio::process::Command;

use nit_app::term::NitError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub host: String,
    pub owner: String,
    pub name: String,
}

/// What makes git read every path it is given as that file's name, never as a pattern: nit
/// names files, and `app/[id]/page.tsx` must not also mean `app/i/page.tsx`.
pub(crate) const LITERAL_PATHS: (&str, &str) = ("GIT_LITERAL_PATHSPECS", "1");

/// Variables that point git at another repository than `dir`'s: one inherited from a hook or a
/// shell would make nit read, or write, the wrong one.
const LOCATION_VARS: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
];

/// git in `dir`, on `dir`'s repository. Optional locks are off: nit's reads run in the
/// background, and a `status` that refreshes the index takes `index.lock` from the user's own
/// `git commit`.
pub(crate) fn command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    for var in LOCATION_VARS {
        cmd.env_remove(var);
    }
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .current_dir(dir)
        .stdin(Stdio::null());
    cmd
}

/// git in `dir`, or `None` when git can't be started.
pub async fn run<I, S>(dir: &Path, args: I) -> Option<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    command(dir)
        .args(args)
        .env(LITERAL_PATHS.0, LITERAL_PATHS.1)
        .output()
        .await
        .ok()
}

/// What git printed, trimmed. A command that fails isn't an error: it gives what it printed,
/// usually nothing.
pub async fn out<I, S>(dir: &Path, args: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run(dir, args)
        .await
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

/// The repository at `root`, opened for one read: about 0.2 ms on a large repository, against
/// 10 ms or more to start git.
// Opened per read: keeping it open needs gix's "parallel" feature (its handle isn't
// Send without it), worth it only if these reads show up in a profile.
pub(crate) fn repo(root: &Path) -> Option<gix::Repository> {
    gix::open(root).ok()
}

/// HEAD's commit, in full; empty when there is none (an empty repository, or no repository).
pub async fn head(root: &Path) -> String {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || {
        repo(&root)
            .and_then(|r| r.head_id().ok().map(|id| id.to_string()))
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

/// The URL `git remote get-url <name>` prints: the fetch URL, with `insteadOf` applied.
fn remote_url(root: &Path, name: &str) -> Option<String> {
    let r = repo(root)?;
    let remote = r.find_remote(name).ok()?;
    let url = remote.url(gix::remote::Direction::Fetch)?;
    Some(url.to_bstring().to_string())
}

/// `refs/remotes/<remote>/HEAD`'s branch, as `git symbolic-ref --short` names it (`origin/main`).
pub fn remote_head(root: &Path, remote: &str) -> Option<String> {
    let r = repo(root)?;
    let reference = r
        .find_reference(format!("refs/remotes/{remote}/HEAD").as_str())
        .ok()?;
    let target = reference.target().try_name()?.as_bstr().to_string();
    target.strip_prefix("refs/remotes/").map(str::to_owned)
}

/// Whether git tracks `path` (it's in the index).
#[must_use]
pub fn tracked(root: &Path, path: &str) -> bool {
    repo(root)
        .and_then(|r| r.index_or_empty().ok())
        .is_some_and(|index| index.entry_by_path(path.into()).is_some())
}

/// The top of the repository `cwd` is in.
pub async fn repo_root(cwd: &Path) -> Option<PathBuf> {
    let top = out(cwd, ["rev-parse", "--show-toplevel"]).await;
    (!top.is_empty()).then(|| PathBuf::from(top))
}

pub async fn exists(root: &Path, git_ref: &str) -> bool {
    let commit = format!("{git_ref}^{{commit}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &commit,
    ];
    run(root, args).await.is_some_and(|o| o.status.success())
}

/// The files whose working copy isn't what `commit` has, by name; `None` when the commit isn't in
/// this clone. A file `commit` has and git doesn't track here is one of them.
pub async fn unlike(root: &Path, commit: &str) -> Option<HashSet<String>> {
    if !exists(root, commit).await {
        return None;
    }
    let args = ["diff", "--name-only", "--no-renames", "-z", "--no-ext-diff"];
    let diff = run(root, args.into_iter().chain([commit, "--"])).await?;
    diff.status.success().then(|| {
        String::from_utf8_lossy(&diff.stdout)
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    })
}

/// How a file changed: for each change, where it starts and how many lines it has in the file
/// before, and the same in the file after. `git diff -U0`'s hunks.
pub type Changes = Vec<((u32, u32), (u32, u32))>;

/// How `path` changed from `commit` to its working copy.
pub async fn changes_since(root: &Path, commit: &str, path: &str) -> Option<Changes> {
    let args = ["diff", "-U0", "--no-color", "--no-ext-diff", "--no-renames"];
    let diff = run(root, args.into_iter().chain([commit, "--", path])).await?;
    diff.status.success().then(|| {
        String::from_utf8_lossy(&diff.stdout)
            .lines()
            .filter_map(hunk_header)
            .collect()
    })
}

/// `@@ -a,b +c,d @@`: `((a, b), (c, d))`. A count left out is 1.
fn hunk_header(line: &str) -> Option<((u32, u32), (u32, u32))> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let range = |r: &str| -> Option<(u32, u32)> {
        match r.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((r.parse().ok()?, 1)),
        }
    };
    let before = range(parts.next()?)?;
    let after = range(parts.next()?.strip_prefix('+')?)?;
    Some((before, after))
}

/// Where line `line` of the file before `changes` (from [`changes_since`]) is after them; `None`
/// when a change took it out.
#[must_use]
pub fn follow_line(line: u32, changes: &Changes) -> Option<u32> {
    moved(
        line,
        changes.iter().map(|&(before, after)| (before, after.1)),
    )
}

/// Where line `line` of the file after `changes` was before them; `None` when a change put it in.
#[must_use]
pub fn line_before(line: u32, changes: &Changes) -> Option<u32> {
    moved(
        line,
        changes.iter().map(|&(before, after)| (after, before.1)),
    )
}

/// `line` moved through changes given as where each starts and how many lines it has on the side
/// `line` is on, and how many it has on the other.
fn moved(line: u32, changes: impl Iterator<Item = ((u32, u32), u32)>) -> Option<u32> {
    let mut at = i64::from(line);
    for ((start, taken), put) in changes {
        // With nothing taken, `start` is the line the new ones come after.
        let after = if taken == 0 { start } else { start + taken - 1 };
        if taken > 0 && (start..=after).contains(&line) {
            return None;
        }
        if line > after {
            at += i64::from(put) - i64::from(taken);
        }
    }
    u32::try_from(at).ok()
}

/// The branch to diff against: `named` when given (or origin's copy of it), else origin's
/// default branch, else main/master.
///
/// # Errors
/// With an explained failure when `named` is not a branch or commit.
pub async fn resolve_base(root: &Path, named: Option<&str>) -> anyhow::Result<String> {
    if let Some(named) = named {
        if exists(root, named).await {
            return Ok(named.to_owned());
        }
        let remote = format!("origin/{named}");
        if exists(root, &remote).await {
            return Ok(remote);
        }
        return Err(NitError::new(
            format!("There's no branch or commit called {named}"),
            Some("It isn't here, and origin doesn't have it either.".into()),
            Some("Fetch it first: git fetch origin".into()),
        )
        .into());
    }
    let head = out(
        root,
        ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .await;
    let first = if head.is_empty() { "main" } else { &head };
    for candidate in [first, "origin/main", "main", "origin/master", "master"] {
        if exists(root, candidate).await {
            return Ok(candidate.to_owned());
        }
    }
    Err(NitError::new(
        "Couldn't tell which branch to compare against",
        Some("This repository has no origin default branch, main or master.".into()),
        Some("Name it: nit <branch>".into()),
    )
    .into())
}

/// A branch and the commit it ends in.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Branch {
    pub name: String,
    pub subject: String,
    /// When that commit was made, in milliseconds.
    pub at: i64,
    /// The branch checked out has all of it: there is nothing on it to review from here.
    pub merged: bool,
}

/// The branches there are beside the one checked out, the most recently committed to first:
/// this clone's own, and those of its remotes as last fetched.
pub async fn branches(root: &Path) -> Vec<Branch> {
    let merged = [
        "for-each-ref",
        "--merged=HEAD",
        "--format=%(refname)",
        "refs/heads",
        "refs/remotes",
    ];
    let listed = out(
        root,
        [
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%09%(symref)%09%(committerdate:unix)%09%(contents:subject)",
            "refs/heads",
            "refs/remotes",
        ],
    );
    let (here, merged, listed) = tokio::join!(current_branch(root), out(root, merged), listed);
    let merged: HashSet<&str> = merged.lines().collect();
    listed
        .lines()
        .filter_map(|l| {
            // A symbolic ref (`origin/HEAD`) is another branch's name, which is listed as itself.
            let mut parts = l.splitn(4, '\t');
            let (full, symbolic) = (parts.next()?, parts.next()?);
            let at = parts.next()?.parse::<i64>().unwrap_or_default() * 1000;
            let subject = parts.next().unwrap_or_default().to_owned();
            let name = match full.strip_prefix("refs/heads/") {
                Some(own) if own == here => return None,
                Some(own) => own,
                None => full.strip_prefix("refs/remotes/")?,
            };
            symbolic.is_empty().then(|| Branch {
                name: name.to_owned(),
                subject,
                at,
                merged: merged.contains(full),
            })
        })
        .collect()
}

pub async fn merge_base(root: &Path, base: &str) -> Option<String> {
    let sha = out(root, ["merge-base", base, "HEAD"]).await;
    (!sha.is_empty()).then_some(sha)
}

pub async fn current_branch(root: &Path) -> String {
    let name = out(root, ["rev-parse", "--abbrev-ref", "HEAD"]).await;
    if name == "HEAD" {
        out(root, ["rev-parse", "--short", "HEAD"]).await
    } else {
        name
    }
}

static SCHEME: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").unwrap_or_else(|_| unreachable!())
});
static SCP: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(?:[^@/]+@)?([^/:]+):(.+)$").unwrap_or_else(|_| unreachable!())
});

/// owner/name from an origin URL in any form git accepts: `git@host:o/r.git`, `https://host/o/r`,
/// `ssh://git@host:port/o/r`. GitHub's SSH-over-443 host (ssh.github.com) means github.com.
#[must_use]
pub fn parse_remote(url: &str) -> Option<Remote> {
    let u = url.trim();
    let u = u.strip_prefix("git+").unwrap_or(u);
    let (host, path) = if let Some(scheme) = SCHEME.find(u) {
        let rest = &u[scheme.end()..];
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
        let host = authority.rsplit('@').next().unwrap_or(authority);
        (host.split(':').next().unwrap_or(host), path)
    } else {
        let caps = SCP.captures(u)?;
        (caps.get(1)?.as_str(), caps.get(2)?.as_str())
    };
    let path = path.trim_matches('/');
    let mut parts = path.strip_suffix(".git").unwrap_or(path).split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if owner.is_empty() || name.is_empty() || host.is_empty() {
        return None;
    }
    let host = host.to_lowercase();
    Some(Remote {
        host: if host == "ssh.github.com" {
            "github.com".into()
        } else {
            host
        },
        owner: owner.into(),
        name: name.into(),
    })
}

/// The origin's default branch, by git alone: what this clone recorded as `origin/HEAD`, else
/// what the origin answers, else `main`.
pub async fn default_branch(root: &Path) -> String {
    let recorded = out(
        root,
        ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .await;
    if let Some(name) = recorded.strip_prefix("origin/") {
        return name.to_owned();
    }
    // "ref: refs/heads/main\tHEAD"
    let asked = out(root, ["ls-remote", "--symref", "origin", "HEAD"]).await;
    asked
        .lines()
        .find_map(|l| l.strip_prefix("ref: refs/heads/"))
        .and_then(|l| l.split_whitespace().next())
        .unwrap_or("main")
        .to_owned()
}

/// The repo's origin remote, or `None` when it has none nit can read.
pub async fn origin(root: &Path) -> Option<Remote> {
    let root = root.to_owned();
    let url = tokio::task::spawn_blocking(move || remote_url(&root, "origin"))
        .await
        .ok()
        .flatten()?;
    parse_remote(&url)
}

/// How a host writes its addresses, by its name. One nit doesn't know is taken as GitHub's
/// shape: GitHub Enterprise has any name, and GitLab sends that shape on to its own.
#[must_use]
pub fn host_kind(host: &str) -> &'static str {
    match host {
        h if h.contains("gitlab") => "gitlab",
        h if h.contains("bitbucket") => "bitbucket",
        h if h.contains("gitea") || h.contains("codeberg") || h.contains("forgejo") => "gitea",
        _ => "github",
    }
}

/// Where the repository is on its host, from the origin's address and the branch's upstream:
/// no sign-in, no API. `base` is the branch the review compares against, and `pr` the pull
/// request it was opened for.
pub async fn host_web(root: &Path, base: &str, pr: Option<u64>) -> Option<nit_app::types::HostWeb> {
    let remote = origin(root).await?;
    let branch = current_branch(root).await;
    let detached = branch.is_empty() || branch == "HEAD";
    let upstream = out(
        root,
        [
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .await;
    // A branch that tracks the base itself (made from it, never pushed) has no commit of its own there.
    // The default branch too, whatever the base is: a review can be compared with something else.
    let default = remote_head(root, "origin").unwrap_or_default();
    let on_default = upstream == default && default.strip_prefix("origin/") != Some(&branch);
    let pushed = !upstream.is_empty() && upstream != base && !on_default;
    let commit = if detached {
        // A pull request's worktree: its head came from the host.
        out(root, ["rev-parse", "HEAD"]).await
    } else if pushed {
        out(
            root,
            ["rev-parse", "--verify", "--quiet", "@{upstream}^{commit}"],
        )
        .await
    } else {
        String::new()
    };
    Some(nit_app::types::HostWeb {
        url: format!("https://{}/{}/{}", remote.host, remote.owner, remote.name),
        kind: host_kind(&remote.host),
        host: remote.host,
        commit: (!commit.is_empty()).then_some(commit),
        branch: (pushed && !detached).then(|| {
            upstream
                .split_once('/')
                .map_or(upstream.clone(), |(_, name)| name.to_owned())
        }),
        pr,
    })
}

/// A stable id for the repository, shared by its clones and worktrees: the origin's
/// host/owner/name, else the first commit.
pub async fn project_id(root: &Path) -> String {
    let key = match origin(root).await {
        Some(r) => format!("{}/{}/{}", r.host, r.owner, r.name).to_lowercase(),
        None => out(root, ["rev-list", "--max-parents=0", "HEAD"]).await,
    };
    let hex = format!("{:x}", Sha1::digest(key.as_bytes()));
    hex[..16].to_owned()
}

/// How many untracked files are diffed at once: 300 of them took 580 ms all at once and 540 ms
/// sixteen at a time.
const UNTRACKED_AT_ONCE: usize = 16;

/// How nit asks git for a patch it reads itself: `git <these> <what to compare>`. Your own git
/// settings are for the diffs you read. A patch nit parses always names its files `a/` and
/// `b/`, keeps a blank context line's space, shows a submodule as its commit, and holds the
/// file's own lines (no external program, no text conversion), so a line in it is a line of
/// the file. A name is written as it is, not quoted for its letters outside ASCII. Lines are
/// matched by the histogram algorithm, as nit's own patches are ([`crate::patch`]).
pub(crate) const PATCH: [&str; 21] = [
    "-c",
    "core.quotePath=false",
    "-c",
    "diff.noprefix=false",
    "-c",
    "diff.mnemonicPrefix=false",
    "-c",
    "diff.srcPrefix=a/",
    "-c",
    "diff.dstPrefix=b/",
    "-c",
    "diff.relative=false",
    "-c",
    "diff.suppressBlankEmpty=false",
    "-c",
    "diff.submodule=short",
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--histogram",
];

/// An untracked file as a patch: one that adds it, or, when the commits under review deleted a
/// file of its name (`deleted`), its change from `base`'s. Two entries for one path, a deletion
/// and an addition, are not a file the page can show.
async fn added_file(
    root: &Path,
    base: &str,
    ignore_space: bool,
    file: String,
    deleted: bool,
) -> Option<Output> {
    if !deleted {
        let compared = ["--no-index", "--", "/dev/null", &file];
        return run(root, PATCH.into_iter().chain(compared)).await;
    }
    let was = format!("{base}:{file}");
    let space = ignore_space.then_some("-w");
    run(
        root,
        PATCH.into_iter().chain(space).chain([was.as_str(), &file]),
    )
    .await
}

/// Each untracked file with its part as git writes it against nothing, written here on every
/// core ([`crate::patch::write_added`]), or `None` for git to write.
async fn added_files(root: &Path, files: Vec<String>) -> Vec<(String, Option<Vec<u8>>)> {
    if files.is_empty() {
        return Vec::new();
    }
    let mut attributes =
        crate::categories::check_attr(root, &files, &crate::patch::ADDED_ATTRIBUTES).await;
    let asked: Vec<(String, HashMap<String, String>)> = files
        .into_iter()
        .map(|f| {
            let a = attributes.remove(&f).unwrap_or_default();
            (f, a)
        })
        .collect();
    let names: Vec<String> = asked.iter().map(|(f, _)| f.clone()).collect();
    let at = root.to_owned();
    let parts = tokio::task::spawn_blocking(move || {
        crate::patch::how(&at).map(|how| crate::patch::write_added(&at, &how, &asked))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| vec![None; names.len()]);
    names.into_iter().zip(parts).collect()
}

/// The patch of the tracked files, `args` ending with the base: git lists the files and pairs
/// renames, and nit writes each file's part from git's objects on every core ([`crate::patch`]).
/// git writes what nit can't, in two runs for all of those files; and the whole patch when that
/// is most of it, or when whitespace is left out (`-w`).
#[cfg(test)]
pub(crate) async fn tracked_patch(root: &Path, args: &[&str]) -> Vec<u8> {
    let (pieces, writer) = tracked_files(root, args, own_by_git(root)).await;
    let files = Arc::new(ReviewPatch::new(pieces, writer));
    files.whole().await.as_bytes().to_vec()
}

/// The tracked files' parts as [`tracked_patch`] writes them, each of nit's left to be written
/// when asked for ([`ReviewPatch`]), with how to write them.
async fn tracked_files(
    root: &Path,
    args: &[&str],
    own: impl std::future::Future<Output = Option<Vec<u8>>>,
) -> (Vec<Piece>, Option<Writer>) {
    let whole = |text: Vec<u8>| {
        (
            ReviewPatch::of_text(&String::from_utf8_lossy(&text)).into_pieces(),
            None,
        )
    };
    if args.contains(&"-w") {
        return whole(by_git(root, args).await);
    }
    let base = args.last().copied().unwrap_or_default();
    let Some((full, short)) = listings(root, base, own).await else {
        return whole(by_git(root, args).await);
    };
    let (raw, short) = (Arc::new(full), Arc::new(short));
    let Some(paths) = crate::patch::listed(&raw).map(|entries| {
        let mut paths: Vec<String> = entries
            .iter()
            .flat_map(|e| [e.from.to_owned(), e.to.to_owned()])
            .collect();
        paths.dedup();
        paths
    }) else {
        return whole(by_git(root, args).await);
    };
    let drivers: Arc<crate::patch::Drivers> = Arc::new(
        crate::categories::check_attr(root, &paths, &["diff"])
            .await
            .into_iter()
            .filter_map(|(path, mut attrs)| Some((path, attrs.remove("diff")?)))
            .collect(),
    );
    let (written, abbrev, from, with) = (
        Arc::clone(&raw),
        Arc::clone(&short),
        root.to_owned(),
        Arc::clone(&drivers),
    );
    // Each part the last list didn't have written on every core and let go: what the list shows
    // of it is kept, for this list and the next.
    let Ok(Some((how, owned, listed))) = tokio::task::spawn_blocking(move || {
        let mut entries = crate::patch::listed(&written)?;
        crate::patch::abbreviated(&mut entries, &abbrev)?;
        let how = crate::patch::how(&from)?;
        let listed: Vec<_> = rows_of(&from, &how, &entries, &with)
            .into_iter()
            .map(|row| row.map(|row| row.piece()))
            .collect();
        let owned: Vec<Owned> = entries.iter().map(Owned::of).collect();
        Some((how, owned, listed))
    })
    .await
    else {
        return whole(by_git(root, args).await);
    };
    let Some(entries) = crate::patch::listed(&raw) else {
        return whole(by_git(root, args).await);
    };
    let left: Vec<&crate::patch::Entry<'_>> = entries
        .iter()
        .zip(&listed)
        .filter(|(_, p)| p.as_ref().is_none_or(Option::is_none))
        .map(|(e, _)| e)
        .collect();
    if left.len() > GIT_WRITES {
        return whole(by_git(root, args).await);
    }
    let Some(mut by_header) = written_by_git(root, args, &left).await else {
        return whole(by_git(root, args).await);
    };
    let mut pieces = Vec::with_capacity(entries.len());
    for ((entry, owned), listed) in entries.iter().zip(owned).zip(listed) {
        if let Some(Some(listed)) = listed {
            pieces.push(ReviewPatch::lazy(owned, listed));
        } else {
            // Nothing for a file only touched: git lists it, and finds no change in it.
            let header = format!("diff --git a/{} b/{}", entry.from, entry.to);
            if let Some(part) = by_header.remove(header.as_bytes()) {
                pieces.extend(Piece::written(&String::from_utf8_lossy(&part)));
            }
        }
    }
    let writer = Writer {
        root: root.to_owned(),
        how,
        drivers,
    };
    (pieces, Some(writer))
}

/// The range's files against the working tree, `--raw -z -M` with whole ids and with git's
/// abbreviations, or `None` when git fails.
/// The row of each entry, from the rows `root`'s last list kept where an entry is
/// written from the same objects, ways and drivers, and written on every core where it isn't:
/// `None` for an entry git must write. Keeps these rows, and the starts of their files, for the
/// next list.
fn rows_of(
    root: &Path,
    how: &crate::patch::How,
    entries: &[crate::patch::Entry<'_>],
    drivers: &crate::patch::Drivers,
) -> Vec<Option<Row>> {
    let keys: Vec<String> = entries
        .iter()
        .map(|e| crate::review_patch::row_key(how, e, drivers))
        .collect();
    let mut kept = crate::review_patch::kept_rows(root);
    // After a restart, or for a list this run hasn't had: the rows kept on disk.
    let on_disk = crate::kept::rows(keys.iter().filter(|key| !kept.contains_key(*key)));
    kept.extend(on_disk);
    let fresh = crate::patch::write_each(
        root,
        how,
        entries,
        drivers,
        |part| ReviewPatch::listed(&part),
        |i| !kept.contains_key(&keys[i]),
    );
    let mut written = Vec::new();
    let rows: Vec<Option<Row>> = keys
        .iter()
        .zip(fresh)
        .map(|(key, fresh)| {
            if let Some(row) = kept.get(key) {
                return Some(row.clone());
            }
            let row = fresh.map(|(piece, start)| Row::new(piece, start));
            written.extend(row.as_ref().map(|row| (key, row.clone())));
            row
        })
        .collect();
    #[cfg(test)]
    tests::count_written(root, written.len());
    crate::kept::keep_rows(written.iter().map(|(key, row)| (*key, row)));
    crate::patch::keep_heads(root, rows.iter().flatten().filter_map(Row::start).collect());
    crate::review_patch::keep_rows(
        root,
        keys.into_iter()
            .zip(&rows)
            .filter_map(|(key, row)| Some((key, row.clone()?)))
            .collect(),
    );
    rows
}

/// The range's listings against the working tree, with `own`: what the checkout changes against
/// HEAD ([`own_by_git`]), read meanwhile.
async fn listings(
    root: &Path,
    base: &str,
    own: impl std::future::Future<Output = Option<Vec<u8>>>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    // HEAD's tree against the base's, read from git's objects, and what the checkout changes:
    // together, the range against the working tree, where a file the checkout changed is listed
    // without an id, for git to write. Each listing twice, with whole ids to read and with git's
    // abbreviations.
    let listing = |compared: &[&str], whole: bool| {
        let mut asked = vec!["diff", "--no-ext-diff", "--raw", "-z", "-M"];
        if whole {
            asked.push("--no-abbrev");
        }
        asked.extend(compared);
        let asked: Vec<String> = asked.into_iter().map(str::to_owned).collect();
        async move {
            run(root, asked)
                .await
                .filter(|o| o.status.success())
                .map(|o| o.stdout)
        }
    };
    let committed = async {
        // Two commits' trees list the same each time: kept until HEAD or the base moves.
        let (r, b) = (root.to_owned(), base.to_owned());
        let key = tokio::task::spawn_blocking(move || {
            with_repo(&r, |r| {
                let head = r.head_id().ok()?.detach();
                let base = r.rev_parse_single(b.as_str()).ok()?.detach();
                Some(format!("{base} {head}"))
            })
        })
        .await
        .ok()
        .flatten();
        if let Some(kept) = key.as_deref().and_then(|key| committed_listing(root, key)) {
            return (Some(kept.0), Some(kept.1));
        }
        let (full, short) = tokio::join!(
            listing(&[base, "HEAD"], true),
            listing(&[base, "HEAD"], false)
        );
        if let (Some(key), Some(full), Some(short)) = (key, &full, &short) {
            keep_committed_listing(root, key, full, short);
        }
        (full, short)
    };
    let (own, (full, short)) = tokio::join!(own, committed);
    let own = own?;
    let joined = match (&full, &short) {
        (Some(full), Some(short)) if !own.is_empty() => {
            crate::patch::with_checkout(full, short, &own)
        }
        _ => None,
    };
    let (full, short) = match joined {
        Some((full, short)) => (Some(full), Some(short)),
        None if own.is_empty() => (full, short),
        // The checkout adds, deletes or renames: git lists the range against it.
        None => tokio::join!(listing(&[base], true), listing(&[base], false)),
    };
    Some((full?, short?))
}

/// What the checkout changes against HEAD, as git lists it: `diff --raw -z --no-abbrev HEAD`.
async fn own_by_git(root: &Path) -> Option<Vec<u8>> {
    run(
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
    .filter(|o| o.status.success())
    .map(|o| o.stdout)
}

/// Each repository's last listings of two commits' trees (whole ids, then git's abbreviations),
/// by the two commits.
type Committed = (String, Vec<u8>, Vec<u8>);
static COMMITTED: LazyLock<std::sync::Mutex<HashMap<PathBuf, Committed>>> =
    LazyLock::new(Default::default);

fn committed_listing(root: &Path, key: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let kept = COMMITTED.lock().ok()?;
    let (at, full, short) = kept.get(root)?;
    (at == key).then(|| (full.clone(), short.clone()))
}

fn keep_committed_listing(root: &Path, key: String, full: &[u8], short: &[u8]) {
    if let Ok(mut kept) = COMMITTED.lock() {
        kept.insert(root.to_owned(), (key, full.to_vec(), short.to_vec()));
    }
}

/// The most files git writes for nit in runs given their names: beyond, it writes the patch.
const GIT_WRITES: usize = 2_000;

/// git's parts for `left`, by each part's first line: renames in a run of their own, so git pairs
/// them as the listing did, and the rest with renames off. `None` when git fails, or writes a
/// part under a first line the listing has no file for (a name it quotes).
async fn written_by_git(
    root: &Path,
    args: &[&str],
    left: &[&crate::patch::Entry<'_>],
) -> Option<HashMap<Vec<u8>, Vec<u8>>> {
    let (pairs, singles): (Vec<_>, Vec<_>) = left.iter().partition(|e| e.status == b'R');
    let run_for = |extra: &'static str, paths: Vec<&str>| {
        let mut asked: Vec<&str> = args.iter().copied().filter(|a| *a != "-M").collect();
        let at = asked.len().saturating_sub(1);
        asked.insert(at, extra);
        asked.push("--");
        asked.extend(paths);
        let asked: Vec<String> = asked.into_iter().map(str::to_owned).collect();
        async move {
            if asked.last().is_some_and(|a| a == "--") {
                return Some(Vec::new());
            }
            run(root, asked)
                .await
                .filter(|o| o.status.success())
                .map(|o| o.stdout)
        }
    };
    let paired = run_for(
        "-M",
        pairs
            .iter()
            .flat_map(|e: &&&crate::patch::Entry<'_>| [e.from, e.to])
            .collect(),
    );
    let single = run_for("--no-renames", singles.iter().map(|e| e.from).collect());
    let (paired, single) = tokio::join!(paired, single);
    let known: HashSet<String> = left
        .iter()
        .map(|e| format!("diff --git a/{} b/{}", e.from, e.to))
        .collect();
    let starts = ENTRY.as_ref()?;
    let mut by_header = HashMap::new();
    for out in [paired?, single?] {
        let mut at: Vec<usize> = starts.find_iter(&out).map(|m| m.start()).collect();
        at.push(out.len());
        for w in at.windows(2) {
            let part = &out[w[0]..w[1]];
            let header = part.split(|&b| b == b'\n').next().unwrap_or_default();
            if !std::str::from_utf8(header).is_ok_and(|h| known.contains(h)) {
                return None;
            }
            by_header.insert(header.to_vec(), part.to_vec());
        }
    }
    Some(by_header)
}

/// `git diff <args>` for the tracked files, written by git, `args` ending with the base. When the
/// checkout holds nothing HEAD doesn't, that is HEAD's tree against the base's: git compares two
/// trees in time linear in the files, where its working-tree diff slows faster than the files
/// grow (8 s against 2.4 s for 100,000 changed files), and a big one is split by folder across
/// runs on every core (0.3 s). A checkout with changes of its own is read as before.
pub(crate) async fn by_git(root: &Path, args: &[&str]) -> Vec<u8> {
    let base = args.last().copied().unwrap_or_default();
    let committed: Vec<String> = args
        .iter()
        .copied()
        .chain(["HEAD"])
        .map(str::to_owned)
        .collect();
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    // Asked while git looks at the working tree (lstat of every file: most of a second for
    // 100,000), and dropped if the checkout has changes of its own.
    let split = async {
        let listed = run(
            root,
            ["diff", "--no-ext-diff", "--raw", "-z", "-M", base, "HEAD"],
        )
        .await
        .filter(|o| o.status.success())?;
        in_folders(
            root,
            &committed,
            &raw_entries(&listed.stdout),
            cores,
            ONE_RUN,
        )
        .await
    };
    // And the one run a small change needs, at the same time: a big one's is stopped unread.
    let whole = command(root)
        .args(&committed)
        .env(LITERAL_PATHS.0, LITERAL_PATHS.1)
        .kill_on_drop(true)
        .output();
    let own = run(root, ["diff", "--no-ext-diff", "--raw", "-z", "HEAD"]);
    let mut whole = std::pin::pin!(whole);
    let mut work = std::pin::pin!(async { tokio::join!(own, split) });
    let mut written = None;
    let (own, split) = loop {
        tokio::select! {
            done = &mut work => break done,
            out = &mut whole, if written.is_none() => written = Some(out),
        }
    };
    if !own.is_some_and(|o| o.status.success() && o.stdout.is_empty()) {
        return run(root, args).await.map_or_default(|o| o.stdout);
    }
    if let Some(patch) = split {
        return patch;
    }
    let written = match written {
        Some(out) => out,
        None => whole.await,
    };
    written.ok().map_or_default(|o| o.stdout)
}

/// Where a file's part of a patch starts.
static ENTRY: std::sync::LazyLock<Option<regex::bytes::Regex>> =
    std::sync::LazyLock::new(|| regex::bytes::Regex::new(r"(?m)^diff --git ").ok());

/// Below this many changed files git writes the patch in one run.
const ONE_RUN: usize = 2_000;
/// The most pathspecs a run is given: git matches every path against each of them.
const SPECS_PER_RUN: usize = 64;
/// The most renamed paths the run that finds renames is given, for the same reason (about 0.3 s
/// for 1,024 against 100,000 files).
const RENAMED_PATHS: usize = 1_024;

/// The patch `git <args>` writes for `entries` (its raw listing, in its order), from runs of whole
/// folders on `cores` cores. They leave renames out (`--no-renames`); one more run, given just
/// the renamed paths, finds those. Each file's part is then put where the listing has it, found
/// by its exact first line. `None` when the change is too small or too spread out to split, or
/// there are parts the listing doesn't name (a name git quotes): one run then.
async fn in_folders(
    root: &Path,
    args: &[String],
    entries: &[Vec<&str>],
    cores: usize,
    one_run: usize,
) -> Option<Vec<u8>> {
    let renames: Vec<&str> = entries
        .iter()
        .filter(|e| e.len() == 2)
        .flatten()
        .copied()
        .collect();
    let runs = by_folder(entries, cores, one_run);
    if runs.len() < 2 || renames.len() > RENAMED_PATHS {
        return None;
    }
    let plain: Vec<String> = args
        .iter()
        .filter(|a| *a != "-M")
        .cloned()
        .chain(["--no-renames".to_owned()])
        .collect();
    let mut asked: Vec<(&[String], Vec<String>)> = runs
        .into_iter()
        .map(|specs| (plain.as_slice(), specs))
        .collect();
    if !renames.is_empty() {
        asked.push((args, renames.iter().map(|p| (*p).to_owned()).collect()));
    }
    // Owned, so the stream of runs is Send whatever lifetimes the paths have.
    let asked: Vec<Vec<String>> = asked
        .into_iter()
        .map(|(args, specs)| {
            args.iter()
                .cloned()
                .chain(["--".to_owned()])
                .chain(specs)
                .collect()
        })
        .collect();
    let parts: Vec<Option<Output>> = futures_util::stream::iter(asked)
        .map(|run_args| async move { run(root, run_args).await })
        .buffered(cores)
        .collect()
        .await;
    let parts: Vec<Vec<u8>> = parts
        .into_iter()
        .map(|p| p.filter(|o| o.status.success()).map(|o| o.stdout))
        .collect::<Option<_>>()?;
    // Each file's part by its first line. A rename's two paths also come out of the folders as a
    // deletion and an addition, under first lines the listing never asks for.
    let entry_starts = ENTRY.as_ref()?;
    let mut by_header: std::collections::HashMap<&[u8], &[u8]> = std::collections::HashMap::new();
    for part in &parts {
        let mut starts: Vec<usize> = entry_starts.find_iter(part).map(|m| m.start()).collect();
        if starts.first() != Some(&0) {
            starts.insert(0, 0);
        }
        starts.push(part.len());
        for w in starts.windows(2) {
            let entry = &part[w[0]..w[1]];
            let header = entry.split(|&b| b == b'\n').next().unwrap_or_default();
            by_header.entry(header).or_insert(entry);
        }
    }
    let mut patch = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    let mut known = std::collections::HashSet::new();
    for entry in entries {
        let (old, new) = (entry[0], entry[entry.len() - 1]);
        let header = format!("diff --git a/{old} b/{new}");
        // A file git writes nothing for (only whitespace changed, under -w) has no part.
        if let Some(part) = by_header.get(header.as_bytes()) {
            patch.extend_from_slice(part);
        }
        known.insert(header);
        // A rename's paths also come out of the folders, as a deletion and an addition.
        if entry.len() == 2 {
            known.extend(entry.iter().map(|p| format!("diff --git a/{p} b/{p}")));
        }
    }
    // A part the listing doesn't name (a name git quotes) means they don't agree.
    by_header
        .keys()
        .all(|h| std::str::from_utf8(h).is_ok_and(|h| known.contains(h)))
        .then_some(patch)
}

/// The paths of each entry of `git diff --raw -z`: one, or a rename's or copy's two. Empty when
/// a name isn't UTF-8.
fn raw_entries(raw: &[u8]) -> Vec<Vec<&str>> {
    let mut fields = raw.split(|&b| b == 0).filter(|f| !f.is_empty());
    let mut entries = Vec::new();
    while let Some(head) = fields.next() {
        // ":<mode> <mode> <sha> <sha> <status>", then its path or paths.
        let status = head.rsplit(|&b| b == b' ').next().and_then(|st| st.first());
        let count = if matches!(status, Some(b'R' | b'C')) {
            2
        } else {
            1
        };
        let paths: Vec<&str> = fields
            .by_ref()
            .take(count)
            .filter_map(|p| std::str::from_utf8(p).ok())
            .collect();
        if paths.len() < count {
            return Vec::new();
        }
        entries.push(paths);
    }
    entries
}

/// The changed paths cut into about `cores` runs of whole folders, each a few pathspecs. None
/// when the change is small, or its files are too spread out for a few folders to hold them.
fn by_folder(entries: &[Vec<&str>], cores: usize, one_run: usize) -> Vec<Vec<String>> {
    let mut paths: Vec<&str> = entries.iter().flatten().copied().collect();
    if paths.len() < one_run {
        return Vec::new();
    }
    // Git's order is the bytes' order.
    paths.sort_unstable();
    paths.dedup();
    let target = paths.len().div_ceil(cores);
    // Folders (or files) of at most `target` paths, in order: a folder too big is cut into what
    // it holds.
    let mut units: Vec<(&str, std::ops::Range<usize>)> = Vec::new();
    let mut stack = vec![("", 0..paths.len())];
    while let Some((prefix, range)) = stack.pop() {
        if range.len() <= target {
            // A folder keeps its slash: "a/b/" is the folder's paths, never a file "a/b".
            units.push((prefix, range));
            continue;
        }
        let mut children = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let rest = &paths[at][prefix.len()..];
            let child = match rest.find('/') {
                Some(slash) => &paths[at][..=prefix.len() + slash],
                None => paths[at],
            };
            let end = at
                + paths[at..range.end].partition_point(|p| {
                    p.starts_with(child) && (child.ends_with('/') || *p == child)
                });
            children.push((child, at..end));
            at = end;
        }
        stack.extend(children.into_iter().rev());
    }
    if units.len() > cores * SPECS_PER_RUN {
        return Vec::new();
    }
    // Units into runs of about `target` paths each.
    let mut runs: Vec<Vec<String>> = vec![Vec::new()];
    let mut size = 0;
    for (spec, range) in &units {
        if size >= target {
            runs.push(Vec::new());
            size = 0;
        }
        size += range.len();
        if let Some(run) = runs.last_mut() {
            run.push((*spec).to_owned());
        }
    }
    runs
}

/// The paths `patch` deletes, each with where its entry is in the text. A name git had to quote
/// is left out: nit asks for names unquoted, so that is one with a quote or a control character.
fn deletions(patch: &str) -> Vec<(&str, std::ops::Range<usize>)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = patch[at..]
        .find("diff --git a/")
        .map(|i| at + i)
        .filter(|&i| i == 0 || patch.as_bytes()[i - 1] == b'\n')
    {
        let end = patch[start + 1..]
            .find("\ndiff --git ")
            .map_or(patch.len(), |i| start + 1 + i + 1);
        let entry = &patch[start..end];
        let mut lines = entry.lines();
        let names = lines.next().and_then(|l| l.strip_prefix("diff --git a/"));
        if let Some(names) = names.filter(|_| {
            lines
                .next()
                .is_some_and(|l| l.starts_with("deleted file mode "))
        }) {
            // `a/<name> b/<name>`, the same name twice.
            let name = &names[..names.len().saturating_sub(3) / 2];
            if names.len() > 3 && names == format!("{name} b/{name}") {
                found.push((name, start..end));
            }
        }
        at = end;
    }
    found
}

/// The review's patch against `base`: committed, staged, unstaged and untracked changes.
/// `ignore_space` leaves out whitespace changes (-w); a file where only whitespace changed drops out.
pub async fn diff(root: &Path, base: &str, ignore_space: bool) -> String {
    let files = review_patch(root, base, ignore_space).await;
    let whole = files.whole().await;
    drop(files);
    Arc::try_unwrap(whole).unwrap_or_else(|whole| whole.as_str().to_owned())
}

/// The review's files against `base`, as [`diff`] has them, each file's part written when asked
/// for.
pub async fn review_patch(root: &Path, base: &str, ignore_space: bool) -> Arc<ReviewPatch> {
    let mut args = PATCH.to_vec();
    args.push("-M");
    if ignore_space {
        args.push("-w");
    }
    args.push(base);
    // What the checkout changes and adds, read while the commits' listings are: from the watch
    // of it, or asked of git, each on its own, when the repository isn't watched.
    let kept = futures_util::FutureExt::shared(Box::pin(async {
        crate::watched::checkout(root).await.map(Arc::new)
    }));
    let own = {
        let kept = kept.clone();
        async move {
            match kept.await {
                Some(kept) => Some(kept.0.clone()),
                None => own_by_git(root).await,
            }
        }
    };
    // NUL between names (-z): a line each would come quoted for any letter outside ASCII, and
    // a quoted name is not the file's. Each new file's part is written here, while the commits'
    // listings are read.
    let untracked = async {
        let listed = match kept.await {
            Some(kept) => kept.1.clone(),
            None => run(root, ["ls-files", "-z", "--others", "--exclude-standard"])
                .await
                .map_or_default(|o| o.stdout),
        };
        let files: Vec<String> = String::from_utf8_lossy(&listed)
            .split('\0')
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
            .collect();
        added_files(root, files).await
    };
    let ((mut pieces, writer), added) =
        tokio::join!(Box::pin(tracked_files(root, &args, own)), untracked);
    // A file the commits deleted that is back on disk, untracked: its one entry is what it is
    // now against the base's, so the deletion's own entry goes.
    let back: HashSet<String> = if added.is_empty() {
        HashSet::new()
    } else {
        let untracked: HashSet<&str> = added.iter().map(|(f, _)| f.as_str()).collect();
        ReviewPatch::drop_deleted(&mut pieces, &untracked)
            .into_iter()
            .collect()
    };
    // What nit couldn't write, git does: one process per file (git has no way to ask for
    // several), a few at a time, in order, so hundreds of them don't start at once.
    let written: Vec<Option<Vec<u8>>> =
        futures_util::stream::iter(added.into_iter().map(|(file, part)| {
            let deleted = back.contains(&file);
            async move {
                match part {
                    Some(part) if !deleted => Some(part),
                    _ => added_file(root, base, ignore_space, file, deleted)
                        .await
                        .map(|o| o.stdout),
                }
            }
        }))
        .buffered(UNTRACKED_AT_ONCE)
        .collect()
        .await;
    for part in written.into_iter().flatten() {
        let text = String::from_utf8_lossy(&part);
        pieces.extend(
            crate::review_patch::parts_of(&text)
                .into_iter()
                .filter_map(|p| Piece::written(&text[p.at])),
        );
    }
    Arc::new(ReviewPatch::new(pieces, writer))
}

/// The file a part of a patch deletes, from its header: `None` for any other part.
pub(crate) fn deleted_by(head: &str) -> Option<&str> {
    deletions(head).first().map(|(name, _)| *name)
}

/// `path` resolved against `root` without touching the disk, as Node's `path.resolve` does.
fn resolve(root: &Path, path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in root.join(path).components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// The real path of `p`, following symlinks through its nearest existing ancestor (new files
/// don't exist yet).
#[must_use]
pub fn real_of(p: &Path) -> PathBuf {
    for dir in p.ancestors() {
        if let Ok(real) = std::fs::canonicalize(dir) {
            return match p.strip_prefix(dir) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    p.to_owned()
}

/// A path inside the repo, not the repo itself, judged as written.
fn in_repo(root: &Path, path: &str) -> anyhow::Result<PathBuf> {
    let full = resolve(root, path);
    match full.strip_prefix(resolve(root, "")) {
        Ok(rel) if !rel.as_os_str().is_empty() => Ok(full),
        _ => anyhow::bail!("path outside repo: {path}"),
    }
}

/// `path` inside the repository, refusing anything that leaves it, symlinks included.
///
/// # Errors
/// When the path escapes the repository.
pub fn safe_path(root: &Path, path: &str) -> anyhow::Result<PathBuf> {
    let full = in_repo(root, path)?;
    if !real_of(&full).starts_with(real_of(&resolve(root, ""))) {
        anyhow::bail!("path outside repo: {path}");
    }
    Ok(full)
}

/// Reads at a full sha (a commit's files never change), kept by how much text they hold: a big
/// review's old sides added up to hundreds of MB.
const MAX_AT_REF_CHARS: u64 = 16_000_000;
static AT_REF: LazyLock<moka::future::Cache<String, Option<String>>> = LazyLock::new(|| {
    moka::future::Cache::builder()
        .max_capacity(MAX_AT_REF_CHARS)
        // A missing file still weighs its key, so misses cannot pile up unbounded.
        .weigher(|key: &String, text: &Option<String>| {
            u32::try_from(key.len() + text.as_ref().map_or(0, String::len)).unwrap_or(u32::MAX)
        })
        .build()
});
static FULL_SHA: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new("^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap_or_else(|_| unreachable!())
});

/// The dated files among `added` (a migration's `20261117234701_…`) that are older than the
/// newest dated file in their folder on `base`: `(added, newest)`. Whatever runs a folder's files
/// in name order runs such a file out of order, or never where it already ran the newer one.
pub async fn backdated(root: &Path, base: &str, added: &[String]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for path in added {
        // Only what runs in name order: a migration (in a migrations or migrate folder, or SQL).
        // A dated note or plan elsewhere sorts by date too, and running out of order means
        // nothing for it.
        let lower = path.to_ascii_lowercase();
        let sql = Path::new(path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sql"));
        if !(lower.contains("migrat") || sql) {
            continue;
        }
        let Some(stamp) = nit_core::stamp(path) else {
            continue;
        };
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let mut args = vec!["ls-tree", "--name-only", base];
        let inside = format!("{folder}/");
        if !folder.is_empty() {
            args.extend(["--", &inside]);
        }
        let listed = out(root, &args).await;
        let newest = listed
            .lines()
            .filter_map(|p| Some((nit_core::stamp(p)?, p)))
            .max();
        if let Some((_, file)) = newest.filter(|(newer, _)| *newer > stamp) {
            found.push((path.clone(), file.to_owned()));
        }
    }
    found
}

/// # Errors
/// When the path is not safe.
pub async fn read_at_ref(root: &Path, git_ref: &str, path: &str) -> anyhow::Result<Option<String>> {
    in_repo(root, path)?;
    let read = async {
        bytes_at(root, git_ref, path)
            .await
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    // At a full sha (the session's merge base) the answer is kept, and asked for once.
    if FULL_SHA.is_match(git_ref) {
        let key = format!("{}\0{git_ref}\0{path}", root.display());
        return Ok(AT_REF.get_with(key, read).await);
    }
    Ok(read.await)
}

/// The blob at `<git_ref>:<path>`, as `git show` prints it; `None` when it isn't a file there.
async fn bytes_at(root: &Path, git_ref: &str, path: &str) -> Option<Vec<u8>> {
    let (root, spec) = (root.to_owned(), format!("{git_ref}:{path}"));
    tokio::task::spawn_blocking(move || blob(&root, &spec))
        .await
        .ok()
        .flatten()
}

/// The bytes `spec` (`<commit>:<path>`) names, when it names a file.
#[must_use]
pub fn blob(root: &Path, spec: &str) -> Option<Vec<u8>> {
    with_repo(root, |r| {
        let object = r.rev_parse_single(spec).ok()?.object().ok()?;
        (object.kind == gix::object::Kind::Blob).then(|| object.detach().data)
    })
}

/// The file the object `id` (full hex) is.
#[must_use]
pub fn blob_by_id(root: &Path, id: &str) -> Option<Vec<u8>> {
    let id = gix::ObjectId::from_hex(id.as_bytes()).ok()?;
    with_repo(root, |r| {
        let object = r.find_object(id).ok()?;
        (object.kind == gix::object::Kind::Blob).then(|| object.detach().data)
    })
}

/// What a thread's kept repository holds of delta bases at most: git keeps 96 MiB in its one
/// thread; a source file's bases are a few KiB, and each reading thread has its own.
const DELTA_BASES: usize = 8 * 1024 * 1024;

/// The repository at `root`, opened once for every thread: they share its packs, which a large
/// repository maps by the gigabyte, and the indexes loaded of them.
fn shared_repo(root: &Path) -> Option<gix::Repository> {
    static OPENED: LazyLock<std::sync::Mutex<HashMap<PathBuf, gix::ThreadSafeRepository>>> =
        LazyLock::new(Default::default);
    let mut opened = OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(r) = opened.get(root) {
        return Some(r.to_thread_local());
    }
    let r = repo(root)?;
    opened.insert(root.to_owned(), r.clone().into_sync());
    Some(r)
}

/// `read` with the repository at `root`. A thread keeps the one it opened, on packs all threads
/// share ([`shared_repo`]); its own cache of delta bases is the thread's. gix looks for new
/// packs when an object isn't in the ones it has.
pub(crate) fn with_repo<T>(
    root: &Path,
    read: impl FnOnce(&gix::Repository) -> Option<T>,
) -> Option<T> {
    thread_local! {
        static OPEN: std::cell::RefCell<Option<(PathBuf, gix::Repository)>> = const { std::cell::RefCell::new(None) };
    }
    OPEN.with_borrow_mut(|open| {
        if open.as_ref().is_none_or(|(at, _)| at != root) {
            let mut r = shared_repo(root)?;
            // The bases of delta chains, as git keeps them: without them every file read
            // inflates its chain from the start (most of 4 s for 100,000 files).
            r.objects.set_pack_cache(|| {
                Box::new(gix::odb::pack::cache::lru::MemoryCappedHashmap::new(
                    DELTA_BASES,
                ))
            });
            *open = Some((root.to_owned(), r));
        }
        read(&open.as_ref()?.1)
    })
}

/// A file's bytes at `git_ref` (an image, say), or `None` when it isn't there or the path isn't
/// safe.
pub async fn bytes_at_ref(root: &Path, git_ref: &str, path: &str) -> Option<Vec<u8>> {
    in_repo(root, path).ok()?;
    bytes_at(root, git_ref, path).await
}

/// The file in the working tree, or `None` when it is missing or not safe.
pub async fn read_working(root: &Path, path: &str) -> Option<String> {
    let bytes = tokio::fs::read(safe_path(root, path).ok()?).await.ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Writes `file` whole: under another name beside it first, then renamed over it, so a reader
/// never sees half a file and a write that fails leaves the file as it was. It keeps the
/// file's permissions, and a link is written through to the file it names.
///
/// # Errors
/// When the folder can't be made or the file written.
pub async fn write_file(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // A name of each write's own: two writes of one file in this process never share it.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(parent) = file.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    // A link stays a link: the file it names is the one replaced.
    let real = tokio::fs::canonicalize(file).await;
    let file = real.as_deref().unwrap_or(file);
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".nit-{}-{write}", std::process::id()));
    let temporary = file.with_file_name(name);
    let written = async {
        tokio::fs::write(&temporary, bytes).await?;
        if let Ok(meta) = tokio::fs::metadata(file).await {
            let _ = tokio::fs::set_permissions(&temporary, meta.permissions()).await;
        }
        tokio::fs::rename(&temporary, file).await
    }
    .await;
    if written.is_err() {
        // Nothing of nit's is left beside the file.
        let _ = tokio::fs::remove_file(&temporary).await;
    }
    written
}

/// `git ls-files`.
pub async fn ls_files(root: &Path) -> Vec<String> {
    // NUL between names: a line each would come quoted for any letter outside ASCII.
    out(root, ["ls-files", "-z"])
        .await
        .split('\0')
        .filter(|f| !f.is_empty())
        .map(str::to_owned)
        .collect()
}

/// One commit, as a list of them shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub email: String,
    /// When it was made, in milliseconds.
    pub at: i64,
    /// The commits it was made on: two or more for a merge.
    pub parents: Vec<String>,
    /// The branches and tags that point at it.
    pub refs: Vec<Ref>,
    /// What its message says after the subject.
    pub body: String,
}

/// What a commit changed: its files, and the lines added and removed in all; none for a merge.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct CommitSize {
    pub add: u32,
    pub del: u32,
    pub files: Vec<CommitFile>,
}

/// A branch or a tag, by the name people call it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Ref {
    pub name: String,
    pub at: RefAt,
}

/// Where a name is kept: a branch here, one on a remote, or a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefAt {
    Here,
    Remote,
    Tag,
}

/// The names in a `%D` written with `--decorate=full`: "HEAD -> refs/heads/x, tag: refs/tags/v1".
/// Refs of other kinds (a stash, nit's own) are left out, and so is a remote's HEAD.
fn refs(decoration: &str) -> Vec<Ref> {
    decoration
        .split(", ")
        .filter_map(|d| {
            let full = d.rsplit(' ').next()?;
            let (name, at) = if let Some(name) = full.strip_prefix("refs/heads/") {
                (name, RefAt::Here)
            } else if let Some(name) = full.strip_prefix("refs/tags/") {
                (name, RefAt::Tag)
            } else {
                let name = full.strip_prefix("refs/remotes/")?;
                (Some(name).filter(|n| !n.ends_with("/HEAD"))?, RefAt::Remote)
            };
            Some(Ref {
                name: name.to_owned(),
                at,
            })
        })
        .collect()
}

/// A file a commit changed, under the name the commit left it with.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommitFile {
    pub path: String,
    pub add: u32,
    pub del: u32,
}

/// The newest `limit` commits of `range` (`main..HEAD`, `HEAD`), newest first, and none before a
/// commit made on it. What each changed is asked apart ([`commit_sizes`]): git diffs every commit
/// for it, 1.1 s for 50 of a large repository's against 0.05 s for the list.
pub async fn commits(root: &Path, range: &str, limit: usize) -> Vec<Commit> {
    let limit = format!("--max-count={limit}");
    let log = [
        "log",
        "--date-order",
        "--decorate=full",
        "--format=%x1e%H%x1f%s%x1f%an%x1f%ae%x1f%P%x1f%D%x1f%ct%x1f%b%x1f",
        &limit,
        range,
        "--",
    ];
    out(root, log)
        .await
        .split('\u{1e}')
        .filter_map(|commit| {
            let mut parts = commit.split('\u{1f}');
            let (sha, subject, author) = (parts.next()?, parts.next()?, parts.next()?);
            let (email, parents, decoration) = (parts.next()?, parts.next()?, parts.next()?);
            let at = parts.next()?.trim().parse::<i64>().ok()? * 1000;
            let body = parts.next()?.trim().to_owned();
            Some(Commit {
                sha: sha.to_owned(),
                subject: subject.to_owned(),
                author: author.to_owned(),
                email: email.to_owned(),
                at,
                parents: parents.split_whitespace().map(str::to_owned).collect(),
                refs: refs(decoration),
                body,
            })
        })
        .collect()
}

/// The commits one run of git is given to diff, at least: starting git costs 10 ms.
const SIZED_AT_ONCE: usize = 4;

/// What each of these commits changed, by its id. They are dealt out to a git per core.
pub async fn commit_sizes(root: &Path, shas: &[String]) -> HashMap<String, CommitSize> {
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let runs = shas.len().div_ceil(SIZED_AT_ONCE).min(cores);
    let hands = (0..runs).map(|hand| {
        let dealt = shas.iter().skip(hand).step_by(runs).map(String::as_str);
        let log = ["log", "--no-walk=unsorted", "--numstat", "-z"];
        let args: Vec<&str> = log
            .into_iter()
            .chain(["--format=%x1e%H%x1f"])
            .chain(dealt)
            .chain(["--"])
            .collect();
        async move { out(root, args).await }
    });
    futures_util::future::join_all(hands)
        .await
        .iter()
        .flat_map(|said| said.split('\u{1e}'))
        .filter_map(|commit| {
            let (sha, stat) = commit.split_once('\u{1f}')?;
            let files = commit_files(stat);
            let size = CommitSize {
                add: files.iter().map(|f| f.add).sum(),
                del: files.iter().map(|f| f.del).sum(),
                files,
            };
            Some((sha.to_owned(), size))
        })
        .collect()
}

/// The files of a `--numstat -z`: "12\t1\tpath\0", and "12\t1\t\0old\0new\0" for a renamed one. A
/// binary file counts no lines ("-").
fn commit_files(stat: &str) -> Vec<CommitFile> {
    let mut fields = stat.split('\0');
    let mut files = Vec::new();
    while let Some(field) = fields.next() {
        let mut counts = field.trim_start_matches('\n').splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (counts.next(), counts.next(), counts.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            fields.nth(1).unwrap_or_default()
        } else {
            path
        };
        files.push(CommitFile {
            path: path.to_owned(),
            add: add.parse().unwrap_or(0),
            del: del.parse().unwrap_or(0),
        });
    }
    files
}

/// What one commit changed, against the commit it was made on, as a patch. `sha` is hex.
pub async fn commit_patch(root: &Path, sha: &str) -> String {
    let patch = async |from: &str| run(root, PATCH.into_iter().chain(["-M", from, sha])).await;
    let printed = match patch(&format!("{sha}^")).await {
        Some(o) if o.status.success() => Some(o),
        // The first commit of all: made on nothing.
        _ => {
            let nothing = out(root, ["hash-object", "-t", "tree", "/dev/null"]).await;
            patch(&nothing).await
        }
    };
    printed.map_or_default(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The commit that last changed each line of a file, as the checkout has it.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Blame {
    pub commits: Vec<Blamed>,
    /// For each line, its place in `commits`; none for a line that isn't committed.
    pub lines: Vec<Option<usize>>,
}

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Blamed {
    pub sha: String,
    pub subject: String,
    pub author: String,
    /// When it was made, in milliseconds.
    pub at: i64,
}

pub async fn blame(root: &Path, path: &str) -> Blame {
    let printed = run(root, ["blame", "--porcelain", "--", path]).await;
    printed.map_or_default(|o| blamed(&String::from_utf8_lossy(&o.stdout)))
}

/// `git blame --porcelain`: each line is "<sha> <old line> <line>", then, the first time a commit
/// comes up, a line for each thing known of it, then a tab and the line's own text.
fn blamed(porcelain: &str) -> Blame {
    let mut blame = Blame::default();
    let mut places: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut at = None;
    for line in porcelain.lines() {
        if line.starts_with('\t') {
            blame.lines.push(at.take());
            continue;
        }
        let (key, said) = line.split_once(' ').unwrap_or((line, ""));
        if key.len() >= 40 && key.bytes().all(|b| b.is_ascii_hexdigit()) {
            at = (!key.bytes().all(|b| b == b'0')).then(|| {
                *places.entry(key).or_insert_with(|| {
                    blame.commits.push(Blamed {
                        sha: key.to_owned(),
                        ..Blamed::default()
                    });
                    blame.commits.len() - 1
                })
            });
            continue;
        }
        let Some(commit) = at.and_then(|i| blame.commits.get_mut(i)) else {
            continue;
        };
        match key {
            "author" => said.clone_into(&mut commit.author),
            "summary" => said.clone_into(&mut commit.subject),
            "committer-time" => commit.at = said.parse::<i64>().unwrap_or(0) * 1000,
            _ => {}
        }
    }
    blame
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The rows each repository's lists wrote, not kept.
    static WRITTEN: LazyLock<std::sync::Mutex<HashMap<PathBuf, usize>>> =
        LazyLock::new(Default::default);

    pub(crate) fn count_written(root: &Path, rows: usize) {
        *WRITTEN.lock().unwrap().entry(root.to_owned()).or_default() += rows;
    }

    /// The rows `root`'s lists wrote.
    pub(crate) fn written(root: &Path) -> usize {
        WRITTEN
            .lock()
            .unwrap()
            .get(root)
            .copied()
            .unwrap_or_default()
    }

    /// Forgets what this run kept of `root`'s lists in memory, as a restart does.
    pub(crate) fn restart(root: &Path) {
        crate::review_patch::kept_rows(root);
        COMMITTED.lock().unwrap().remove(root);
    }

    #[tokio::test]
    async fn a_merge_names_both_the_commits_it_joins_and_a_commit_the_names_on_it() {
        let dir = repo();
        let d = dir.path();
        git(d, &["checkout", "-q", "-b", "side"]);
        std::fs::write(d.join("side.txt"), "s\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "side"]);
        git(d, &["checkout", "-q", "main"]);
        git(d, &["merge", "-q", "--no-ff", "-m", "joined", "side"]);
        git(d, &["tag", "v1"]);
        git(d, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(d, &["update-ref", "refs/nit/kept", "HEAD"]);
        let said = commits(d, "HEAD", 5).await;
        let tip = |r: &str| git(d, &["rev-parse", r]).trim().to_owned();
        assert_eq!(said[0].parents, [tip("main^1"), tip("side")]);
        let named =
            |c: &Commit| -> Vec<_> { c.refs.iter().map(|r| (r.name.clone(), r.at)).collect() };
        let mut on_tip = named(&said[0]);
        on_tip.sort_by_key(|(name, _)| name.clone());
        assert_eq!(
            on_tip,
            [
                ("main".to_owned(), RefAt::Here),
                ("origin/main".to_owned(), RefAt::Remote),
                ("v1".to_owned(), RefAt::Tag),
            ]
        );
        assert_eq!(named(&said[1]), [("side".to_owned(), RefAt::Here)]);
        assert_eq!(said[1].email, "t@t");
    }

    #[tokio::test]
    async fn a_commits_patch_is_what_it_changed_alone_the_first_ones_too() {
        let dir = repo();
        let d = dir.path();
        std::fs::write(d.join("a.txt"), "two\n").unwrap();
        git(d, &["commit", "-qam", "second"]);
        let sha = |r: &str| git(d, &["rev-parse", r]).trim().to_owned();
        let second = commit_patch(d, &sha("HEAD")).await;
        assert!(second.contains("-one\n+two"), "{second}");
        let first = commit_patch(d, &sha("HEAD^")).await;
        assert!(
            first.contains("new file mode") && first.contains("+one"),
            "{first}"
        );
    }

    #[tokio::test]
    async fn blame_says_who_last_changed_each_line_and_nothing_of_one_not_committed() {
        let dir = repo();
        let d = dir.path();
        std::fs::write(d.join("a.txt"), "one\ntwo\n").unwrap();
        git(d, &["commit", "-qam", "adds two"]);
        std::fs::write(d.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        let said = blame(d, "a.txt").await;
        let of = |line: usize| said.lines[line].map(|i| said.commits[i].subject.as_str());
        assert_eq!(
            [of(0), of(1), of(2)],
            [Some("init"), Some("adds two"), None]
        );
        assert_eq!(said.commits[0].author, "t");
        assert!(said.commits[0].at > 0);
        assert_eq!(blame(d, "gone.txt").await, Blame::default());
    }

    #[tokio::test]
    async fn commits_come_newest_first_with_the_lines_each_changed() {
        let dir = repo();
        let d = dir.path();
        std::fs::write(d.join("f.txt"), "a\nb\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "two lines, one comma"]);
        std::fs::write(d.join("f.txt"), "a\nc\nd\n").unwrap();
        git(d, &["commit", "-qam", "one changed, one new"]);
        git(d, &["commit", "-q", "--allow-empty", "-m", "nothing"]);
        let listed = commits(d, "HEAD", 3).await;
        let shas: Vec<_> = listed.iter().map(|c| c.sha.clone()).collect();
        let sizes = commit_sizes(d, &shas).await;
        let said: Vec<_> = listed
            .into_iter()
            .map(|c| (c.subject, sizes[&c.sha].add, sizes[&c.sha].del))
            .collect();
        assert_eq!(
            said,
            [
                ("nothing".to_owned(), 0, 0),
                ("one changed, one new".to_owned(), 2, 1),
                ("two lines, one comma".to_owned(), 2, 0),
            ]
        );
    }

    #[tokio::test]
    async fn a_commit_says_which_files_it_changed_and_what_its_message_goes_on_to_say() {
        let dir = repo();
        let d = dir.path();
        std::fs::write(d.join("a b.txt"), "1\n2\n3\n4\n5\n").unwrap();
        std::fs::write(d.join("bin"), [0u8, 159, 146, 150]).unwrap();
        git(d, &["add", "."]);
        git(
            d,
            &["commit", "-q", "-m", "Two files", "-m", "Why.\n\n- one"],
        );
        git(d, &["mv", "a b.txt", "c.txt"]);
        std::fs::write(d.join("c.txt"), "1\n2\n3\n4\n5\n6\n").unwrap();
        git(d, &["commit", "-qam", "Renamed"]);
        let file = |path: &str, add, del| CommitFile {
            path: path.to_owned(),
            add,
            del,
        };
        let said = commits(d, "HEAD", 2).await;
        let sizes = commit_sizes(d, &[said[0].sha.clone(), said[1].sha.clone()]).await;
        let files = |i: usize| &sizes[&said[i].sha].files;
        assert_eq!(*files(0), [file("c.txt", 1, 0)]);
        assert_eq!(said[0].body, "");
        assert_eq!(*files(1), [file("a b.txt", 5, 0), file("bin", 0, 0)]);
        assert_eq!(said[1].body, "Why.\n\n- one");
    }

    #[tokio::test]
    async fn a_line_is_followed_through_the_lines_added_and_taken_above_it() {
        let dir = repo();
        let d = dir.path();
        let lines: Vec<String> = (1..=20).map(|i| format!("l{i}")).collect();
        std::fs::write(d.join("f.txt"), lines.join("\n") + "\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "f"]);
        let head = git(d, &["rev-parse", "HEAD"]);
        // Three new lines after l2, l5 changed, l10 and l11 gone.
        let mut text: Vec<String> = (1..=20).map(|i| format!("l{i}")).collect();
        text[4] = "five".into();
        text.drain(9..11);
        for (i, new) in ["a", "b", "c"].iter().enumerate() {
            text.insert(2 + i, (*new).into());
        }
        std::fs::write(d.join("f.txt"), text.join("\n") + "\n").unwrap();
        let changes = changes_since(d, head.trim(), "f.txt").await.unwrap();
        let at = |line| follow_line(line, &changes);
        assert_eq!(at(1), Some(1));
        assert_eq!(at(3), Some(6));
        assert_eq!(at(5), None);
        assert_eq!(at(9), Some(12));
        assert_eq!(at(10), None);
        assert_eq!(at(12), Some(13));
        assert_eq!(at(20), Some(21));
        // And back.
        let back = |line| line_before(line, &changes);
        assert_eq!(back(6), Some(3));
        assert_eq!(back(3), None);
        assert_eq!(back(8), None);
        assert_eq!(back(13), Some(12));
        assert_eq!(back(21), Some(20));
        assert_eq!(hunk_header("@@ -0,0 +1,3 @@"), Some(((0, 0), (1, 3))));
        assert_eq!(follow_line(1, &vec![((0, 0), (1, 3))]), Some(4));
    }

    #[tokio::test]
    async fn a_patch_cut_into_runs_by_folder_is_the_one_patch() {
        use std::fmt::Write as _;
        let dir = repo();
        let d = dir.path();
        let write = |p: &str, text: &str| {
            let file = d.join(p);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let body = |i: usize, edit: &str| {
            (0..30).fold(String::new(), |mut out, n| {
                let _ = writeln!(out, "line {i} {n}{}", if n == 5 { edit } else { "" });
                out
            })
        };
        let names: Vec<String> = (0..60)
            .map(|i| match i % 6 {
                0 => format!("a/f{i}.ts"),
                1 => format!("a/b/f{i}.ts"),
                2 => format!("c/f{i}.ts"),
                3 => format!("sp ace/f{i}.ts"),
                4 => format!("e-f/f{i}.ts"),
                _ => format!("f{i}.ts"),
            })
            .collect();
        for (i, n) in names.iter().enumerate() {
            write(n, &body(i, ""));
        }
        write("e", "a file that becomes a folder\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "base"]);
        let base = git(d, &["rev-parse", "HEAD"]).trim().to_owned();
        for (i, n) in names.iter().enumerate().skip(1) {
            // Some only gain a trailing space: under -w git writes nothing for them.
            write(n, &body(i, if i % 5 == 0 { " " } else { " changed" }));
        }
        // Renamed into another folder, deleted, and a file turned into a folder: "e" is a
        // pathspec that takes "e/" too, and git puts "e-f/" between them.
        git(d, &["mv", &names[0], "c/moved.ts"]);
        git(d, &["rm", "-q", "-f", &names[7]]);
        git(d, &["rm", "-q", "e"]);
        write("e/inside.ts", "now a folder\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "change"]);
        let mut args: Vec<String> = PATCH.iter().map(|a| (*a).to_owned()).collect();
        args.extend(["-M".to_owned(), base.clone(), "HEAD".to_owned()]);
        let whole = run(d, &args).await.unwrap().stdout;
        let listed = run(
            d,
            ["diff", "--no-ext-diff", "--raw", "-z", "-M", &base, "HEAD"],
        )
        .await
        .unwrap()
        .stdout;
        let entries = raw_entries(&listed);
        assert!(entries.iter().any(|e| e.len() == 2), "a rename");
        let mut spaced = args.clone();
        spaced.insert(spaced.len() - 2, "-w".to_owned());
        let whole_spaced = run(d, &spaced).await.unwrap().stdout;
        assert!(whole_spaced.len() < whole.len(), "-w leaves files out");
        for cores in [2, 3, 4, 7] {
            for (args, whole) in [(&args, &whole), (&spaced, &whole_spaced)] {
                let cut = in_folders(d, args, &entries, cores, 1).await;
                assert_eq!(
                    String::from_utf8_lossy(&cut.expect("cut into runs")),
                    String::from_utf8_lossy(whole),
                    "{cores} cores, {args:?}"
                );
            }
        }
        // A small change stays one run.
        assert_eq!(in_folders(d, &args, &entries, 4, 1000).await, None);
        // So does one with a name git quotes: its part's first line isn't the listing's.
        write("c/q\"uote.ts", "quoted\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "quoted"]);
        let listed = run(
            d,
            ["diff", "--no-ext-diff", "--raw", "-z", "-M", &base, "HEAD"],
        )
        .await
        .unwrap()
        .stdout;
        assert_eq!(
            in_folders(d, &args, &raw_entries(&listed), 4, 1).await,
            None
        );
    }

    /// A throwaway repo with one commit on main.
    pub(crate) fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "init"]);
        dir
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let o = std::process::Command::new("git")
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }

    #[test]
    fn git_runs_on_its_own_folder_without_optional_locks() {
        let cmd = command(Path::new("."));
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        for var in LOCATION_VARS {
            assert!(envs.contains(&(OsStr::new(var), None)), "{var}");
        }
        assert!(envs.contains(&(OsStr::new("GIT_OPTIONAL_LOCKS"), Some(OsStr::new("0")))));
    }

    #[test]
    fn parse_remote_reads_every_origin_form_git_accepts() {
        let want = Some(Remote {
            host: "github.com".into(),
            owner: "acme".into(),
            name: "shop".into(),
        });
        assert_eq!(
            parse_remote("ssh://git@ssh.github.com:443/acme/shop.git"),
            want
        );
        assert_eq!(parse_remote("git@github.com:acme/shop.git"), want);
        assert_eq!(parse_remote("https://github.com/acme/shop"), want);
        assert_eq!(parse_remote("https://github.com/acme/shop.git/"), want);
        assert_eq!(parse_remote("git+https://github.com/acme/shop.git"), want);
        assert_eq!(
            parse_remote("ssh://git@ghe.example.com:2222/team/tool.git"),
            Some(Remote {
                host: "ghe.example.com".into(),
                owner: "team".into(),
                name: "tool".into()
            })
        );
        assert_eq!(parse_remote("not a remote"), None);
        assert_eq!(parse_remote(""), None);
    }

    #[tokio::test]
    async fn the_branches_to_compare_with_leave_out_the_one_checked_out() {
        let dir = repo();
        let root = dir.path();
        git(root, &["branch", "feature/a"]);
        git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(
            root,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        let found = branches(root).await;
        let mut names: Vec<_> = found.iter().map(|b| b.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["feature/a", "origin/main"]);
        let subject = git(root, &["log", "-1", "--format=%s"]);
        assert!(
            found
                .iter()
                .all(|b| b.subject == subject.trim() && b.at > 0),
            "each with its last commit: {found:?}"
        );
        assert!(
            found.iter().all(|b| b.merged),
            "both are where main is: {found:?}"
        );
        git(root, &["checkout", "-q", "feature/a"]);
        std::fs::write(root.join("new.txt"), "new").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "Ahead"]);
        git(root, &["checkout", "-q", "main"]);
        let ahead = branches(root).await;
        let ahead = ahead.iter().find(|b| b.name == "feature/a").unwrap();
        assert_eq!((ahead.subject.as_str(), ahead.merged), ("Ahead", false));
    }

    #[tokio::test]
    async fn base_branch_and_project() {
        let dir = repo();
        let root = repo_root(dir.path()).await.unwrap();
        assert_eq!(
            std::fs::canonicalize(&root).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap()
        );
        assert_eq!(resolve_base(&root, None).await.unwrap(), "main");
        assert_eq!(resolve_base(&root, Some("main")).await.unwrap(), "main");
        let e = resolve_base(&root, Some("nope")).await.unwrap_err();
        assert_eq!(e.to_string(), "There's no branch or commit called nope");
        // Never an option of git's.
        assert!(resolve_base(&root, Some("--all")).await.is_err());
        assert_eq!(current_branch(&root).await, "main");
        let head = git(&root, &["rev-parse", "HEAD"]);
        assert_eq!(
            merge_base(&root, "main").await.as_deref(),
            Some(head.trim())
        );
        assert_eq!(merge_base(&root, "nope").await, None);
        let id = project_id(&root).await;
        assert_eq!(
            id,
            format!("{:x}", Sha1::digest(head.trim()))
                .get(..16)
                .unwrap()
        );
        git(
            &root,
            &["remote", "add", "origin", "git@github.com:Acme/Shop.git"],
        );
        assert_eq!(
            project_id(&root).await,
            format!("{:x}", Sha1::digest("github.com/acme/shop"))[..16]
        );
        git(&root, &["checkout", "-q", "--detach"]);
        assert_eq!(
            current_branch(&root).await,
            git(&root, &["rev-parse", "--short", "HEAD"]).trim()
        );
    }

    #[tokio::test]
    async fn the_files_unlike_a_commit_are_the_edited_removed_and_untracked_ones() {
        let dir = repo();
        let d = dir.path();
        for name in [
            "same.ts",
            "edited.ts",
            "naïve.ts",
            "gone.ts",
            "untracked.ts",
        ] {
            std::fs::write(d.join(name), "one\n").unwrap();
        }
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "a"]);
        let head = head(d).await;
        assert_eq!(unlike(d, &head).await, Some(HashSet::new()));
        std::fs::write(d.join("edited.ts"), "two\n").unwrap();
        std::fs::write(d.join("naïve.ts"), "two\n").unwrap();
        std::fs::remove_file(d.join("gone.ts")).unwrap();
        git(d, &["rm", "-q", "--cached", "untracked.ts"]);
        let unlike_now = unlike(d, &head).await.unwrap();
        let mut names: Vec<&str> = unlike_now.iter().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["edited.ts", "gone.ts", "naïve.ts", "untracked.ts"]);
        // A commit this clone doesn't have says nothing, rather than that nothing differs.
        assert_eq!(unlike(d, &"0".repeat(40)).await, None);
    }

    #[tokio::test]
    async fn diff_has_tracked_and_untracked_changes() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "one  \ntwo\n").unwrap();
        std::fs::write(root.join("new.txt"), "fresh\n").unwrap();
        let d = diff(root, "main", false).await;
        assert!(d.contains("+two"), "{d}");
        assert!(d.contains("+fresh"), "{d}");
        assert!(d.contains("b/new.txt"), "{d}");
        std::fs::write(root.join("a.txt"), "one  \n").unwrap();
        assert!(!diff(root, "main", true).await.contains("a.txt"));
    }

    /// A file deleted in a commit and back on disk untracked is one entry, not a deletion and
    /// an addition of the same path (sidwebworks/nit#3).
    #[tokio::test]
    async fn a_file_the_branch_deleted_that_is_back_untracked_is_one_entry() {
        let dir = repo();
        let root = dir.path();
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/notes.md"), "original\n").unwrap();
        std::fs::write(root.join("gone.md"), "gone\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "base"]);
        git(root, &["branch", "was"]);
        git(root, &["rm", "-q", "docs/notes.md", "gone.md"]);
        git(root, &["commit", "-qm", "delete them"]);
        let entries =
            |d: &str, path: &str| d.matches(&format!("diff --git a/{path} b/{path}")).count();

        // Back with other text: one entry, a change from the base's.
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/notes.md"), "recreated\n").unwrap();
        let d = diff(root, "was", false).await;
        assert_eq!(entries(&d, "docs/notes.md"), 1, "{d}");
        assert!(d.contains("-original") && d.contains("+recreated"), "{d}");
        assert!(
            !d.contains("new file mode") && d.matches("deleted file mode").count() == 1,
            "{d}"
        );
        // One only deleted is still a deletion.
        assert_eq!(entries(&d, "gone.md"), 1, "{d}");
        assert!(d.contains("-gone"), "{d}");

        // Back as it was in the base: nothing changed, so no entry at all.
        std::fs::write(root.join("docs/notes.md"), "original\n").unwrap();
        let d = diff(root, "was", false).await;
        assert_eq!(entries(&d, "docs/notes.md"), 0, "{d}");
        // Back with only its spacing changed, and spacing left out: no entry either.
        std::fs::write(root.join("docs/notes.md"), "original  \n").unwrap();
        assert_eq!(entries(&diff(root, "was", true).await, "docs/notes.md"), 0);
        assert_eq!(entries(&diff(root, "was", false).await, "docs/notes.md"), 1);
    }

    /// git quotes a name it prints when the name has letters outside ASCII: nit reads names
    /// that are never quoted for that.
    #[tokio::test]
    async fn a_file_named_in_any_letters_is_in_the_patch_and_the_list() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("naïve.txt"), "one\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "named"]);
        std::fs::write(root.join("naïve.txt"), "two\n").unwrap();
        std::fs::write(root.join("café.txt"), "fresh\n").unwrap();
        let d = diff(root, "HEAD", false).await;
        assert!(d.contains("diff --git a/naïve.txt b/naïve.txt"), "{d}");
        assert!(d.contains("diff --git a/café.txt b/café.txt"), "{d}");
        assert!(d.contains("+fresh"), "an untracked one is read: {d}");
        assert_eq!(ls_files(root).await, ["a.txt", "naïve.txt"]);
    }

    /// The patch is nit's to read, whatever your git config makes of a diff you read yourself.
    #[tokio::test]
    async fn the_patch_reads_the_same_whatever_your_diff_settings() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "one\n\nthree\nfour\n").unwrap();
        git(root, &["commit", "-qam", "more lines"]);
        std::fs::write(root.join("a.txt"), "one\n\nthree\nFOUR\n").unwrap();
        std::fs::write(root.join("new.txt"), "fresh\n").unwrap();
        let plain = diff(root, "HEAD", false).await;
        assert!(plain.contains("diff --git a/a.txt b/a.txt"), "{plain}");
        for setting in [
            "diff.mnemonicPrefix",
            "diff.noprefix",
            "diff.suppressBlankEmpty",
        ] {
            git(root, &["config", setting, "true"]);
            assert_eq!(diff(root, "HEAD", false).await, plain, "{setting}");
            git(root, &["config", "--unset", setting]);
        }
    }

    #[tokio::test]
    async fn paths_stay_inside_the_repo() {
        let dir = repo();
        let root = dir.path();
        assert!(safe_path(root, "a.txt").is_ok());
        assert!(safe_path(root, "new/dir/file.txt").is_ok());
        assert!(safe_path(root, "../x").is_err());
        assert!(safe_path(root, "").is_err());
        assert!(safe_path(root, "/etc/passwd").is_err());
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
        assert!(safe_path(root, "link/secret").is_err());
        assert_eq!(read_working(root, "a.txt").await.as_deref(), Some("one\n"));
        assert_eq!(read_working(root, "missing.txt").await, None);
        assert_eq!(read_working(root, "../a.txt").await, None);

        std::fs::write(root.join("a.txt"), "changed\n").unwrap();
        let head = git(root, &["rev-parse", "HEAD"]);
        for _ in 0..2 {
            assert_eq!(
                read_at_ref(root, head.trim(), "a.txt")
                    .await
                    .unwrap()
                    .as_deref(),
                Some("one\n")
            );
        }
        assert_eq!(read_at_ref(root, "main", "gone.txt").await.unwrap(), None);
        assert!(read_at_ref(root, "main", "../a.txt").await.is_err());
        assert_eq!(
            bytes_at_ref(root, "main", "a.txt").await.as_deref(),
            Some(&b"one\n"[..])
        );
        assert_eq!(ls_files(root).await, ["a.txt"]);
    }

    /// What the git program says, for comparing: stdout, or `None` when it fails.
    fn by_git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
        let o = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        o.status.success().then_some(o.stdout)
    }

    fn trimmed(b: Option<Vec<u8>>) -> Option<String> {
        b.map(|b| String::from_utf8_lossy(&b).trim().to_owned())
    }

    /// gix's reads give what git gives, in each shape a repository can be in.
    async fn same_as_git(d: &Path) {
        let head = trimmed(by_git(d, &["rev-parse", "HEAD"])).unwrap();
        assert_eq!(super::head(d).await, head, "HEAD");
        for spec in [
            "HEAD:a.txt",
            "main:a.txt",
            "main:dir/b.txt",
            "HEAD~1:a.txt",
            "main:gone.txt",
            "main:dir",
            &format!("{head}:a.txt"),
        ] {
            assert_eq!(
                blob(d, spec),
                by_git(d, &["show", spec]).filter(|_| !spec.ends_with(":dir")),
                "{spec}"
            );
        }
        assert_eq!(
            remote_url(d, "origin"),
            trimmed(by_git(d, &["remote", "get-url", "origin"])),
            "origin"
        );
        assert_eq!(
            remote_head(d, "origin"),
            trimmed(by_git(
                d,
                &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]
            )),
            "origin/HEAD"
        );
        for path in ["a.txt", "dir/b.txt", "untracked.txt"] {
            assert_eq!(
                tracked(d, path),
                by_git(d, &["ls-files", "--error-unmatch", path]).is_some(),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn in_process_reads_match_git() {
        let dir = repo();
        let d = dir.path();
        std::fs::create_dir(d.join("dir")).unwrap();
        std::fs::write(d.join("dir/b.txt"), "b\n").unwrap();
        std::fs::write(d.join("a.txt"), "two\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-qm", "two"]);
        std::fs::write(d.join("untracked.txt"), "u\n").unwrap();
        // An origin spelled through insteadOf, and its HEAD pointing at main.
        git(d, &["config", "url.https://github.com/.insteadOf", "gh:"]);
        git(d, &["remote", "add", "origin", "gh:acme/widgets.git"]);
        git(d, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(
            d,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );
        assert_eq!(
            remote_url(d, "origin").as_deref(),
            Some("https://github.com/acme/widgets.git")
        );
        same_as_git(d).await;
        // Packed refs.
        git(d, &["pack-refs", "--all"]);
        same_as_git(d).await;
        // A detached HEAD.
        git(d, &["checkout", "-q", "--detach", "HEAD~1"]);
        same_as_git(d).await;
        // A linked worktree.
        git(d, &["checkout", "-q", "main"]);
        let wt = tempfile::tempdir().unwrap();
        let w = wt.path().join("w");
        git(
            d,
            &["worktree", "add", "-q", "-b", "other", w.to_str().unwrap()],
        );
        std::fs::write(w.join("a.txt"), "three\n").unwrap();
        git(&w, &["commit", "-qam", "three"]);
        std::fs::write(w.join("untracked.txt"), "u\n").unwrap();
        same_as_git(&w).await;
        // No repository at all.
        let none = tempfile::tempdir().unwrap();
        assert_eq!(super::head(none.path()).await, "");
        assert_eq!(blob(none.path(), "HEAD:a.txt"), None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn writes_of_one_file_at_once_each_land_whole() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        let (a, b) = (vec![b'a'; 1 << 20], vec![b'b'; 1 << 20]);
        for _ in 0..20 {
            let (x, y) = tokio::join!(write_file(&file, &a), write_file(&file, &b));
            x.unwrap();
            y.unwrap();
            let got = std::fs::read(&file).unwrap();
            assert!(got == a || got == b, "a mix of both writes");
        }
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "only the file, no temporary beside it");
    }

    #[tokio::test]
    async fn a_dated_file_older_than_its_folders_newest_on_the_base_is_backdated() {
        let dir = repo();
        let root = dir.path();
        std::fs::create_dir_all(root.join("db/migrations")).unwrap();
        for name in ["20261117205342_a.sql", "20261118225421_b.sql"] {
            std::fs::write(root.join("db/migrations").join(name), "select 1;\n").unwrap();
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "migrations"]);
        let added = [
            "db/migrations/20261117234701_late.sql",
            "db/migrations/20261119125737_fine.sql",
            "db/seed.sql",
            "notes/2026-01-01-new-folder.md",
        ]
        .map(String::from);
        assert_eq!(
            backdated(root, "main", &added).await,
            [(
                "db/migrations/20261117234701_late.sql".to_owned(),
                "db/migrations/20261118225421_b.sql".to_owned()
            )]
        );
    }
}
