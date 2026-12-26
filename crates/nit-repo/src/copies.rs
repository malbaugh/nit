//! nit's own copies of repositories, for a link to one you have no clone of
//! (`nit://github.com/acme/shop/blob/main/src/total.ts`). A copy is a partial clone in nit's data
//! folder: every branch's commits and folders, and only the files something reads, fetched when
//! git first needs them. It is brought up to date each time a link to it opens.
//!
//! A copy is for reading. Each branch, tag or commit a link shows is checked out in a worktree of
//! its own beside the copy's clone, and moved when the branch has: what is written there is lost.
//! A copy no link has opened for [`UNUSED_FOR`] is removed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use tokio::io::AsyncWriteExt;

use crate::checkout::slug;
use crate::fetch;
use crate::git::{self, Remote};
use crate::github::token;
use nit_app::progress::{Say, Step};
use nit_app::store::data_dir;
use nit_app::sync::lock;
use nit_app::term::explained;

/// How long a copy stays with no link opening it.
pub const UNUSED_FOR: Duration = Duration::from_hours(30 * 24);

/// Touched each time a link opens the copy: when it was last used.
const USED: &str = ".used";

/// Where nit keeps its copies.
#[must_use]
pub fn dir() -> PathBuf {
    data_dir().join("copies")
}

/// Whether `path` is in one of nit's copies: a folder for reading, not your work.
#[must_use]
pub fn holds(path: &Path) -> bool {
    Copies::default().holds(path)
}

/// What a link asks to see of a repository, as git will be asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Want<'a> {
    /// The default branch.
    Repo,
    /// A branch, tag or commit, and maybe a path after it, together as a link has them
    /// (`feat/rates/src/total.ts`): the copy says where the ref ends.
    At(&'a str),
    /// What a commit changed, against its first parent.
    Commit(&'a str),
    /// `base...head`, `base..head`, or `head` against the default branch. Both are compared from
    /// where they part, as nit compares a branch with its base.
    Compare(&'a str),
}

/// What a copy shows for a link: the worktree, the base it is compared with (the commit itself
/// where there is nothing to compare), and the file the link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub root: PathBuf,
    pub clone: PathBuf,
    pub base: String,
    pub path: Option<String>,
}

/// nit's copies: the folder they are in, and where they are cloned from.
pub struct Copies {
    dir: PathBuf,
    /// The tests' forge, a folder of bare repositories (`<forge>/acme/shop.git`), in place of
    /// the host (`NIT_TEST_FORGE`): a copy's origin is its folder there.
    forge: Option<PathBuf>,
}

impl Default for Copies {
    fn default() -> Self {
        #[cfg(debug_assertions)]
        let forge = std::env::var_os("NIT_TEST_FORGE").map(PathBuf::from);
        #[cfg(not(debug_assertions))]
        let forge = None;
        Self { dir: dir(), forge }
    }
}

/// What git is given to read `remote`: your GitHub sign-in, when the host is GitHub's and you
/// are signed in, so a private repository copies too. Never a prompt behind the page.
async fn reading(remote: &Remote, forge: Option<&Path>) -> Vec<(String, String)> {
    let mut env = vec![("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned())];
    if forge.is_none() && git::host_kind(&remote.host) == "github" {
        if let Some(token) = token(&remote.host).await {
            env.extend(fetch::signed_in(remote, &token));
        }
    }
    env
}

/// git in the copy, reading `remote` as [`reading`] says.
async fn run(at: &Path, env: &[(String, String)], args: &[&str]) -> anyhow::Result<()> {
    let out = git::command(at)
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .output()
        .await
        .map_err(|_| explained("git isn't installed", None, "Install git and try again."))?;
    if out.status.success() {
        return Ok(());
    }
    Err(anyhow::anyhow!(
        "git {}: {}",
        args.first().copied().unwrap_or_default(),
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

/// One at a time on a copy: two links to the same repository at once would both clone it, or
/// move one worktree two ways.
async fn turn(folder: &Path) -> tokio::sync::OwnedMutexGuard<()> {
    static TURNS: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
        LazyLock::new(Mutex::default);
    let turn = lock(&TURNS).entry(folder.to_owned()).or_default().clone();
    turn.lock_owned().await
}

impl Copies {
    /// Whether `path` is in one of these copies.
    #[must_use]
    pub fn holds(&self, path: &Path) -> bool {
        git::real_of(path).starts_with(git::real_of(&self.dir))
    }

    /// The copy's own folder (`<copies>/github.com/acme/shop`), which its worktrees are in too.
    /// GitHub doesn't tell `Acme/Shop` from `acme/shop`, so neither does a copy.
    fn folder(&self, remote: &Remote) -> PathBuf {
        self.dir
            .join(remote.host.to_lowercase())
            .join(remote.owner.to_lowercase())
            .join(remote.name.to_lowercase())
    }

    /// What git reads `remote` with here.
    async fn reading(&self, remote: &Remote) -> Vec<(String, String)> {
        reading(remote, self.forge.as_deref()).await
    }

    /// The copy of `remote`, made or brought up to date: its clone, inside its folder, with the
    /// worktrees beside it as beside a clone of yours.
    ///
    /// # Errors
    /// Explained: a repository that isn't there, or that you can't read.
    pub async fn copy(&self, remote: &Remote, say: &Say) -> anyhow::Result<PathBuf> {
        let _turn = turn(&self.folder(remote)).await;
        self.copied(remote, &self.reading(remote).await, say).await
    }

    async fn copied(
        &self,
        remote: &Remote,
        env: &[(String, String)],
        say: &Say,
    ) -> anyhow::Result<PathBuf> {
        let folder = self.folder(remote);
        let clone = folder.join(remote.name.to_lowercase());
        let repo = format!("{}/{}", remote.owner, remote.name);
        std::fs::create_dir_all(&folder)?;
        // Used now: a copy that is in use isn't one to remove.
        let _ = std::fs::write(folder.join(USED), "");
        if clone.join(".git").is_dir() {
            let step = Step::start(say, format!("Bringing nit's copy of {repo} up to date"));
            // A copy that can't be brought up to date still shows what it has.
            let fetched = run(&clone, env, &["fetch", "--quiet", "--prune", "origin"]).await;
            step.done(if fetched.is_ok() {
                ""
            } else {
                "couldn't reach the host"
            });
            return Ok(clone);
        }
        let step = Step::start(say, format!("Copying {repo} from {}", remote.host));
        // Cloned beside and renamed: a clone cut off half way is never taken for a copy.
        let next = folder.join(".cloning");
        let _ = std::fs::remove_dir_all(&next);
        let from = self.forge.as_ref().map_or_else(
            || url(remote),
            |forge| {
                format!(
                    "file://{}/{}/{}.git",
                    forge.display(),
                    remote.owner,
                    remote.name
                )
            },
        );
        let next_arg = next.display().to_string();
        let args = [
            "clone",
            "--quiet",
            "--filter=blob:none",
            "--no-checkout",
            "--",
            from.as_str(),
            next_arg.as_str(),
        ];
        if let Err(e) = run(&folder, env, &args).await {
            let _ = std::fs::remove_dir_all(&next);
            let _ = std::fs::remove_file(folder.join(USED));
            let _ = std::fs::remove_dir(&folder);
            return Err(explained(
                format!("Couldn't copy {repo} from {}", remote.host),
                Some(e.to_string()),
                "Check the link. For a private repository, sign in to its host in Settings → Connections.",
            ));
        }
        std::fs::rename(&next, &clone)?;
        step.done("");
        Ok(clone)
    }

    /// The copy of `remote`, with what `want` names checked out: made or brought up to date first.
    ///
    /// # Errors
    /// Explained: a repository, branch, tag or commit that isn't there, or a checkout that failed.
    pub async fn show(&self, remote: &Remote, want: &Want<'_>, say: &Say) -> anyhow::Result<Shown> {
        let _turn = turn(&self.folder(remote)).await;
        let env = self.reading(remote).await;
        let clone = self.copied(remote, &env, say).await?;
        let default =
            git::remote_head(&clone, "origin").unwrap_or_else(|| "origin/main".to_owned());
        let (label, head, base, path) = match want {
            Want::Repo => {
                let sha = commit(&clone, &env, &default).await?;
                (default, sha.clone(), sha, None)
            }
            Want::At(text) => {
                let (name, sha, path) = split_ref(&clone, &env, text).await?;
                (name, sha.clone(), sha, path)
            }
            Want::Commit(sha) => {
                let sha = commit(&clone, &env, sha).await?;
                let parent = format!("{sha}^");
                let base = if git::exists(&clone, &parent).await {
                    git::out(
                        &clone,
                        ["rev-parse", "--verify", "--end-of-options", &parent],
                    )
                    .await
                } else {
                    // The first commit: nothing before it to compare with.
                    sha.clone()
                };
                (sha[..12.min(sha.len())].to_owned(), sha, base, None)
            }
            Want::Compare(text) => {
                let (from, to) = text
                    .split_once("...")
                    .or_else(|| text.split_once(".."))
                    .map_or((None, *text), |(a, b)| (Some(a), b));
                let from = match from {
                    Some(from) => named(&clone, from).await,
                    None => default,
                };
                let from = commit(&clone, &env, &from).await?;
                let name = named(&clone, to).await;
                let to = commit(&clone, &env, &name).await?;
                (name, to, from, None)
            }
        };
        let root = place(&clone, &env, &label, &head).await?;
        Ok(Shown {
            root,
            clone,
            base,
            path,
        })
    }

    /// Fetches, in one go, the files `root`'s review reads at the commit it is compared from
    /// (`base`, from where it parts with HEAD): a copy has only what was checked out. Otherwise
    /// each would be fetched as it is first read, and only by git; nit reads most of them itself.
    pub async fn prefetch(&self, root: &Path, remote: &Remote, base: &str) {
        let Some(from) = git::merge_base(root, base).await else {
            return;
        };
        let args = [
            "diff",
            "--raw",
            "-z",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
            &from,
            "HEAD",
        ];
        let Some(raw) = git::run(root, args).await.filter(|o| o.status.success()) else {
            return;
        };
        let ids = old_blobs(&String::from_utf8_lossy(&raw.stdout));
        let at = root.to_owned();
        let missing = tokio::task::spawn_blocking(move || {
            let Ok(repo) = gix::open(&at) else {
                return Vec::new();
            };
            ids.into_iter()
                .filter(|id| {
                    gix::ObjectId::from_hex(id.as_bytes()).is_ok_and(|oid| !repo.has_object(oid))
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        if missing.is_empty() {
            return;
        }
        let env = self.reading(remote).await;
        // As git fetches what a partial clone is missing: these objects, and nothing negotiated.
        let spawned = git::command(root)
            .args([
                "-c",
                "fetch.negotiationAlgorithm=noop",
                "fetch",
                "--quiet",
                "origin",
            ])
            .args([
                "--no-tags",
                "--no-write-fetch-head",
                "--recurse-submodules=no",
            ])
            .args(["--filter=blob:none", "--stdin"])
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let wanted = format!("{}\n", missing.join("\n"));
            let _ = stdin.write_all(wanted.as_bytes()).await;
        }
        let _ = child.wait().await;
    }

    /// Removes the copies no link has opened for [`UNUSED_FOR`]: the folders that went, for the
    /// reviews in them to be forgotten.
    #[must_use]
    pub fn forget_unused(&self) -> Vec<PathBuf> {
        let now = SystemTime::now();
        let folders = |dir: &Path| -> Vec<PathBuf> {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        };
        let mut gone = Vec::new();
        for host in folders(&self.dir) {
            for owner in folders(&host) {
                for repo in folders(&owner) {
                    let used = std::fs::metadata(repo.join(USED))
                        .or_else(|_| std::fs::metadata(&repo))
                        .and_then(|m| m.modified())
                        .ok();
                    let is_old = used
                        .and_then(|at| now.duration_since(at).ok())
                        .is_some_and(|age| age > UNUSED_FOR);
                    if is_old && std::fs::remove_dir_all(&repo).is_ok() {
                        gone.push(repo);
                    }
                }
                // Gone once it holds nothing.
                let _ = std::fs::remove_dir(&owner);
            }
            let _ = std::fs::remove_dir(&host);
        }
        gone
    }
}

/// Where the copy of `remote` is cloned from: its address on the host.
fn url(remote: &Remote) -> String {
    format!(
        "https://{}/{}/{}.git",
        remote.host, remote.owner, remote.name
    )
}

/// How git names the branch or tag `name` in a copy: its branches are the origin's.
async fn named(clone: &Path, name: &str) -> String {
    let branch = format!("origin/{name}");
    if git::exists(clone, &branch).await {
        branch
    } else {
        name.to_owned()
    }
}

/// The commit `name` is at, in full. A commit the copy hasn't got yet (one of a pull request, or
/// of a branch since deleted) is fetched by its full id, as the host lets anyone who can read the
/// repository do.
async fn commit(clone: &Path, env: &[(String, String)], name: &str) -> anyhow::Result<String> {
    let is_sha = name.len() == 40 && name.bytes().all(|b| b.is_ascii_hexdigit());
    if !git::exists(clone, name).await && is_sha {
        let _ = run(
            clone,
            env,
            &["fetch", "--quiet", "--no-tags", "origin", name],
        )
        .await;
    }
    if !git::exists(clone, name).await {
        let shown = name.strip_prefix("origin/").unwrap_or(name);
        return Err(explained(
            format!("There's no branch, tag or commit {shown}"),
            Some("The repository doesn't have it, or not any more.".into()),
            "Check the link.",
        ));
    }
    let commit = format!("{name}^{{commit}}");
    Ok(git::out(
        clone,
        ["rev-parse", "--verify", "--end-of-options", &commit],
    )
    .await)
}

/// `feat/rates/src/total.ts` told apart: the branch, tag or commit it starts with (as git names
/// it, and where it is), and the path after it. A branch can have slashes in its name; two refs
/// can't be each other's start (git refuses `feat` beside `feat/rates`), so only one fits.
async fn split_ref(
    clone: &Path,
    env: &[(String, String)],
    text: &str,
) -> anyhow::Result<(String, String, Option<String>)> {
    let cuts = text
        .char_indices()
        .filter(|(_, c)| *c == '/')
        .map(|(i, _)| i)
        .chain([text.len()]);
    for cut in cuts {
        let (name, rest) = text.split_at(cut);
        let path = rest.trim_start_matches('/');
        let path = (!path.is_empty()).then(|| path.to_owned());
        for candidate in [format!("origin/{name}"), format!("refs/tags/{name}")] {
            if git::exists(clone, &candidate).await {
                let sha = commit(clone, env, &candidate).await?;
                return Ok((name.to_owned(), sha, path));
            }
        }
        let is_sha = (4..=40).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_hexdigit());
        if is_sha {
            let sha = commit(clone, env, name).await?;
            return Ok((sha[..12].to_owned(), sha, path));
        }
    }
    let name = text.split('/').next().unwrap_or(text);
    Err(explained(
        format!("There's no branch, tag or commit {name}"),
        Some("The repository doesn't have it, or not any more.".into()),
        "Check the link.",
    ))
}

/// `sha` checked out in the copy's worktree for `label` (`shop-at-main`): made, or moved to it.
async fn place(
    clone: &Path,
    env: &[(String, String)],
    label: &str,
    sha: &str,
) -> anyhow::Result<PathBuf> {
    let name = clone.file_name().map_or_default(|n| n.to_string_lossy());
    let label = label.strip_prefix("origin/").unwrap_or(label);
    let into = clone.with_file_name(format!("{name}-at-{}", slug(label)));
    let failed = |e: anyhow::Error| {
        explained(
            format!("Couldn't check out {label}"),
            Some(e.to_string()),
            "Try the link again. If it fails again, remove nit's copy of the repository: nit makes it again.",
        )
    };
    if into.join(".git").is_file() {
        let args = ["checkout", "--quiet", "--detach", "--force", sha];
        run(&into, env, &args).await.map_err(failed)?;
        return Ok(into);
    }
    // A folder left from a worktree that went: git lets go of it, and it is made again.
    let _ = std::fs::remove_dir_all(&into);
    let _ = run(clone, env, &["worktree", "prune"]).await;
    let into_arg = into.display().to_string();
    let args = [
        "worktree", "add", "--quiet", "--detach", "--force", &into_arg, sha,
    ];
    run(clone, env, &args).await.map_err(failed)?;
    Ok(into)
}

/// The files' ids on the old side of `git diff --raw -z --no-abbrev`: what was there before, and
/// is a file (not a submodule's commit).
fn old_blobs(raw: &str) -> Vec<String> {
    let none = "0".repeat(40);
    raw.split('\0')
        .filter_map(|field| field.strip_prefix(':'))
        .filter_map(|head| {
            let mut parts = head.split(' ');
            let (mode, _, old) = (parts.next()?, parts.next()?, parts.next()?);
            (mode != "160000" && mode != "000000" && old != none).then(|| old.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::git::tests::git;
    use nit_app::progress::unsaid;

    /// A repository on the test forge (`<forge>/acme/shop.git`), with `main` and `feat/rates`.
    fn forge(dir: &Path) -> PathBuf {
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("total.ts"), "a\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "one"]);
        git(&work, &["checkout", "-q", "-b", "feat/rates"]);
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::write(work.join("src/rate.ts"), "b\n").unwrap();
        std::fs::write(work.join("total.ts"), "c\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "two"]);
        git(&work, &["checkout", "-q", "main"]);
        let forge = dir.join("forge");
        let bare = forge.join("acme/shop.git");
        std::fs::create_dir_all(forge.join("acme")).unwrap();
        git(
            dir,
            &[
                "clone",
                "-q",
                "--bare",
                work.to_str().unwrap(),
                bare.to_str().unwrap(),
            ],
        );
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        forge
    }

    fn shop() -> Remote {
        Remote {
            host: "github.com".into(),
            owner: "acme".into(),
            name: "shop".into(),
        }
    }

    #[tokio::test]
    async fn a_link_shows_a_branch_a_file_a_commit_and_a_comparison_from_one_copy() {
        let dir = tempfile::tempdir().unwrap();
        let copies = Copies {
            dir: dir.path().join("copies"),
            forge: Some(forge(dir.path())),
        };
        let show = |want: Want<'static>| {
            let copies = &copies;
            async move { copies.show(&shop(), &want, &unsaid).await }
        };
        let repo = show(Want::Repo).await.unwrap();
        assert!(copies.holds(&repo.root));
        assert!(repo.root.ends_with("github.com/acme/shop/shop-at-main"));
        assert_eq!(
            std::fs::read_to_string(repo.root.join("total.ts")).unwrap(),
            "a\n"
        );
        assert_eq!(git::head(&repo.root).await, repo.base, "nothing to compare");

        let file = show(Want::At("feat/rates/src/rate.ts")).await.unwrap();
        assert_eq!(file.path.as_deref(), Some("src/rate.ts"));
        assert!(file.root.ends_with("shop-at-feat-rates"));
        assert_eq!(
            std::fs::read_to_string(file.root.join("total.ts")).unwrap(),
            "c\n"
        );

        let head = git::head(&file.root).await;
        let at = Box::leak(head.clone().into_boxed_str());
        let commit = show(Want::Commit(at)).await.unwrap();
        assert_eq!(git::head(&commit.root).await, head);
        let changed = git::out(&commit.root, ["diff", "--name-only", &commit.base, "HEAD"]).await;
        assert_eq!(changed, "src/rate.ts\ntotal.ts");

        let compare = show(Want::Compare("main...feat/rates")).await.unwrap();
        assert_eq!(compare.root, file.root, "the branch's worktree");

        let missing = show(Want::At("nope/x.ts")).await.unwrap_err();
        assert!(missing
            .to_string()
            .contains("There's no branch, tag or commit nope"));
        // Opened just now: not one to remove.
        assert_eq!(copies.forget_unused(), Vec::<PathBuf>::new());
    }

    #[tokio::test]
    async fn the_files_a_change_had_before_are_fetched_in_one_go() {
        let dir = tempfile::tempdir().unwrap();
        let copies = Copies {
            dir: dir.path().join("copies"),
            forge: Some(forge(dir.path())),
        };
        let want = Want::Compare("main...feat/rates");
        let compare = copies.show(&shop(), &want, &unsaid).await.unwrap();
        // Only the branch was checked out: `main`'s total.ts isn't in the copy yet.
        let old = || git::blob(&compare.root, &format!("{}:total.ts", compare.base));
        assert_eq!(old(), None);
        copies.prefetch(&compare.root, &shop(), &compare.base).await;
        assert_eq!(old().as_deref(), Some(&b"a\n"[..]));
    }

    #[test]
    fn the_files_before_a_change_are_its_old_side_less_new_files_and_submodules() {
        let a = "a".repeat(40);
        let (b, z) = ("b".repeat(40), "0".repeat(40));
        let raw = format!(
            ":100644 100644 {a} {b} M\0x.ts\0:000000 100644 {z} {b} A\0new.ts\0:160000 160000 {b} {a} M\0sub\0"
        );
        assert_eq!(old_blobs(&raw), vec![a]);
    }
}
