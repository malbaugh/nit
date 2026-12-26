//! `nit 2227`, `nit #2227`, `nit <pr-url>`: a pull request in its own worktree.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};

use serde::Deserialize;

use crate::config;
use crate::fetch::Origin;
use crate::git;
use crate::github::{token, Api, ApiError};
use nit_app::progress::{Say, Step};
use nit_app::sync::lock;
use nit_app::term::{self, color as c, explained};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrRef {
    pub owner: Option<String>,
    pub name: Option<String>,
    pub number: u64,
}

/// `2227`, `#2227`, or a pull request URL (github.com or GitHub Enterprise).
#[must_use]
pub fn parse_pr_arg(arg: Option<&str>) -> Option<PrRef> {
    let arg = arg?;
    let digits = arg.strip_prefix('#').unwrap_or(arg);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(PrRef {
            owner: None,
            name: None,
            number: digits.parse().ok()?,
        });
    }
    let rest = arg
        .strip_prefix("https://")
        .or_else(|| arg.strip_prefix("http://"))?;
    let mut parts = rest.split('/');
    let (_host, owner, name, pull, number) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
    if owner.is_empty() || name.is_empty() || pull != "pull" || digits.is_empty() {
        return None;
    }
    Some(PrRef {
        owner: Some(owner.to_owned()),
        name: Some(name.to_owned()),
        number: digits.parse().ok()?,
    })
}

/// The checked-out pull request: where it is, and the names to show.
#[derive(Debug, Clone)]
pub struct Opened {
    pub path: PathBuf,
    pub base: String,
    pub base_name: String,
    pub head: String,
    pub number: u64,
    pub title: String,
    /// The checkout is behind the pull request and nit left it there: why, for the reviewer.
    pub behind: Option<String>,
    /// It is a worktree that already had the branch, not one nit made for the pull request:
    /// what it holds besides the pull request's commits is someone's work.
    pub reused: bool,
    /// The host wasn't asked which branch the pull request is against (no sign-in, or a host
    /// nit has no API for): `base` is the origin's default branch, which is usually it.
    pub base_assumed: bool,
}

/// The ref a host of `kind` (`git::host_kind`) keeps pull request `number`'s head at, for a
/// plain `git fetch`. Bitbucket Cloud keeps none.
#[must_use]
pub fn pull_ref(kind: &str, number: u64) -> Option<String> {
    match kind {
        "gitlab" => Some(format!("refs/merge-requests/{number}/head")),
        "bitbucket" => None,
        _ => Some(format!("refs/pull/{number}/head")),
    }
}

/// What a host of `kind` calls pull request `number`.
fn named(kind: &str, number: u64) -> String {
    if kind == "gitlab" {
        format!("merge request !{number}")
    } else {
        format!("pull request #{number}")
    }
}

#[derive(Deserialize)]
struct Pr {
    number: u64,
    title: String,
    state: String,
    html_url: String,
    merged_at: Option<String>,
    head: Head,
    base: BaseRef,
    /// You may push to its branch, though it is in a fork.
    #[serde(default)]
    maintainer_can_modify: bool,
}

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
    repo: Option<HeadRepo>,
}

#[derive(Deserialize)]
struct HeadRepo {
    full_name: String,
    clone_url: String,
    ssh_url: String,
}

#[derive(Deserialize)]
struct BaseRef {
    #[serde(rename = "ref")]
    name: String,
}

impl Pr {
    /// The local branch for the pull request in `repo`: its own branch when it is `repo`'s, else
    /// nit's `pr-<n>`. A fork's branch shares only its name with `repo`'s: a fork's `main` is not
    /// your `main`.
    fn local_branch(&self, repo: &str) -> String {
        let same_repo = self
            .head
            .repo
            .as_ref()
            .is_some_and(|r| r.full_name.eq_ignore_ascii_case(repo));
        if same_repo {
            self.head.name.clone()
        } else {
            format!("pr-{}", self.number)
        }
    }
}

/// A branch to review on its own, against its base: the worktree that has it checked out, else
/// a new one beside the main checkout, as for a pull request, from the local branch or the one
/// remote that has it. `true` with a worktree nit didn't make: what it holds is someone's work.
///
/// # Errors
/// Explained: a name that isn't a branch here or on a remote.
pub async fn checkout_branch(root: &Path, branch: &str) -> anyhow::Result<(PathBuf, bool)> {
    let refs = [
        format!("refs/heads/{branch}"),
        format!("refs/remotes/origin/{branch}"),
    ];
    let mut known = false;
    if !branch.starts_with('-') {
        for r in &refs {
            known |= git::run(root, ["rev-parse", "--verify", "--quiet", r])
                .await
                .is_some_and(|o| o.status.success());
        }
    }
    if !known {
        return Err(explained(
            format!("There's no branch {branch} here"),
            Some("It isn't a branch of this repository or of its origin.".into()),
            "Name a branch, a pull request, or a repository folder.",
        ));
    }
    let main = main_checkout(root).await;
    let list = worktrees(root, &main, branch).await;
    if let Some(path) = worktree_with(&list, branch, branch) {
        let reused = !is_own(&path, &main, branch);
        return Ok((path, reused));
    }
    let into = free_worktree(&main, branch, &list);
    let into_arg = into.display().to_string();
    match git::run(root, ["worktree", "add", into_arg.as_str(), branch]).await {
        Some(o) if o.status.success() => {}
        Some(o) => {
            return Err(explained(
                format!("Couldn't check out {branch}"),
                Some(format!(
                    "git worktree add: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                )),
                "Check the repository's state and try again.",
            ))
        }
        None => {
            return Err(explained(
                "git isn't installed",
                None,
                "Install git and try again.",
            ))
        }
    }
    crate::packages::link(&main, &into).await;
    Ok((into, false))
}

/// The main checkout of the repository `root` is a worktree of; `root` when git can't say.
async fn main_checkout(root: &Path) -> PathBuf {
    let common = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let common = git::out(root, common).await;
    Path::new(&common)
        .parent()
        .map_or_else(|| root.to_path_buf(), Path::to_path_buf)
}

/// `git worktree list --porcelain`, once git has let go of the worktrees nit made for `branch` whose
/// folders you deleted: it holds on to the branch for them, and wouldn't check it out again. A
/// locked one stays, as git keeps it.
async fn worktrees(root: &Path, main: &Path, branch: &str) -> String {
    let list = || git::out(root, ["worktree", "list", "--porcelain"]);
    let listed = list().await;
    let mut let_go = false;
    for path in listed.lines().filter_map(|l| l.strip_prefix("worktree ")) {
        if is_own(Path::new(path), main, branch) && !Path::new(path).exists() {
            git::run(root, ["worktree", "remove", "--force", path]).await;
            let_go = true;
        }
    }
    if let_go {
        list().await
    } else {
        listed
    }
}

/// Where nit checks `branch` out: `own_worktree`, or where that name is taken the next free one
/// after it (`app-feat-2`). What is there may hold someone's work: nit neither uses nor removes it.
/// A folder that is gone but still in `list` (`git worktree list --porcelain`), as a locked one is,
/// is taken too: git makes no worktree there.
fn free_worktree(main: &Path, branch: &str, list: &str) -> PathBuf {
    let own = own_worktree(main, branch);
    let taken = |p: &Path| {
        p.symlink_metadata().is_ok()
            || list
                .lines()
                .filter_map(|l| l.strip_prefix("worktree "))
                .any(|l| Path::new(l) == p)
    };
    if !taken(&own) {
        return own;
    }
    let name = own
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    (2..=99u32)
        .map(|n| own.with_file_name(format!("{name}-{n}")))
        .find(|p| !taken(p))
        .unwrap_or(own)
}

/// Whether `path` is a worktree nit made for `branch`: at one of `free_worktree`'s names.
fn is_own(path: &Path, main: &Path, branch: &str) -> bool {
    let (path, own) = (git::real_of(path), own_worktree(main, branch));
    let own = own.parent().map_or_else(
        || own.clone(),
        |dir| git::real_of(dir).join(own.file_name().unwrap_or_default()),
    );
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let (Some(at), Some(first)) = (name(&path), name(&own)) else {
        return false;
    };
    path.parent() == own.parent()
        && at.strip_prefix(first.as_str()).is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix('-')
                    .is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 1))
        })
}

/// The name nit gives `branch`'s worktree: beside the main checkout `main`, after both.
fn own_worktree(main: &Path, branch: &str) -> PathBuf {
    main.parent().unwrap_or(main).join(format!(
        "{}-{}",
        main.file_name().map_or_default(|n| n.to_string_lossy()),
        slug(branch)
    ))
}

pub(crate) fn slug(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut out = String::new();
    for ch in lower.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

/// The worktree that already has `branch` or `local` checked out, from `git worktree list --porcelain`.
/// One whose folder is gone (git calls it prunable) is not one.
fn worktree_with(list: &str, branch: &str, local: &str) -> Option<PathBuf> {
    list.split("\n\n").find_map(|block| {
        let has = |b: &str| block.lines().any(|l| l == format!("branch refs/heads/{b}"));
        if !(has(branch) || has(local)) || block.lines().any(|l| l.starts_with("prunable")) {
            return None;
        }
        block
            .lines()
            .find_map(|l| l.strip_prefix("worktree "))
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
    })
}

/// Puts a pull request in a worktree and returns where, plus the base to diff against. Uses a
/// `checkout` command when any config layer sets one, else the built-in: reuse a worktree that
/// already has the PR's branch, or make one beside the main checkout.
///
/// `command` is the checkout command the run that asks was given (`NIT_COMMANDS_CHECKOUT` where
/// `nit` was typed): it wins over every config layer, for this one checkout. The server's own
/// environment is not that run's. `say` is told of each step.
///
/// # Errors
/// With an explained failure.
pub async fn checkout_pr(
    root: &Path,
    pr_ref: &PrRef,
    command: Option<&str>,
    say: &Say,
) -> anyhow::Result<Opened> {
    // Asked for twice at once (from the page and a terminal), the second finds the first's folder.
    static OPENING: Turns = LazyLock::new(Mutex::default);
    let step = Step::start(say, format!("Finding pull request #{}", pr_ref.number));
    let _turn = turn(&OPENING, root, pr_ref.number).await;
    let Some(remote) = git::origin(root).await else {
        return Err(explained(
            "This repository isn't on GitHub",
            Some("nit opens pull requests from the repository's origin remote, and it has none on GitHub.".into()),
            "Run nit inside a clone of the repository the pull request is in.",
        ));
    };
    if let (Some(owner), Some(name)) = (&pr_ref.owner, &pr_ref.name) {
        if format!("{owner}/{name}").to_lowercase()
            != format!("{}/{}", remote.owner, remote.name).to_lowercase()
        {
            return Err(explained(
                format!("That pull request is in {owner}/{name}"),
                Some(format!(
                    "This is a clone of {}/{}.",
                    remote.owner, remote.name
                )),
                format!("Run nit inside a clone of {owner}/{name}."),
            ));
        }
    }
    // Only GitHub has an API nit reads, and only when signed in: otherwise git alone.
    let kind = git::host_kind(&remote.host);
    let auth = match kind {
        "github" => token(&remote.host).await,
        _ => None,
    };
    let Some(auth) = auth else {
        let web = format!("https://{}/{}/{}", remote.host, remote.owner, remote.name);
        let command = checkout_command(root, command);
        step.done("");
        return by_git(root, kind, &web, pr_ref.number, command, say).await;
    };
    let hub = Hub {
        api: Api::new(&remote.host, &auth),
        origin: Origin::on_github(&remote, &auth),
        repo: format!("{}/{}", remote.owner, remote.name),
    };
    let command = checkout_command(root, command);
    // The first time, its commits are on their way while GitHub is asked about it.
    let ahead = if command.is_none() && !is_fetched(root, pr_ref.number).await {
        let (root, origin, number) = (root.to_owned(), hub.origin.clone(), pr_ref.number);
        // Apart, so one that turns out not to be needed is let finish, not cut off in the middle.
        Some(tokio::spawn(async move {
            fetch_once(&root, &origin, number).await
        }))
    } else {
        None
    };
    let pr = find_pr(&hub.api, &hub.repo, pr_ref.number).await?;
    step.done(&format!("{} → {}", pr.head.name, pr.base.name));

    let placed = if let Some(command) = command {
        let env = [
            ("NIT_PR", pr.number.to_string()),
            ("NIT_BRANCH", pr.head.name.clone()),
            ("NIT_URL", pr.html_url.clone()),
            ("NIT_REPO_ROOT", root.display().to_string()),
        ];
        let step = Step::start(say, "Running your checkout command");
        let path = run_checkout_command(root, &command, &env).await?;
        step.done(&folder(&path));
        hub.fetch_base(&path, &pr, ahead).await;
        Placed {
            path,
            behind: None,
            reused: false,
        }
    } else {
        hub.place(root, &pr, ahead, say).await?
    };
    Ok(Opened {
        path: placed.path,
        base: format!("origin/{}", pr.base.name),
        base_name: pr.base.name,
        head: pr.head.name,
        number: pr.number,
        title: pr.title,
        behind: placed.behind,
        reused: placed.reused,
        base_assumed: false,
    })
}

/// A repository on GitHub, as nit asks it and fetches from it.
struct Hub {
    api: Api,
    origin: Origin,
    repo: String,
}

/// A pull request's folder: `Opened`'s own `behind` and `reused`.
struct Placed {
    path: PathBuf,
    behind: Option<String>,
    reused: bool,
}

/// A pull request's fetch under way: the base branch it brings with it.
type Ahead = tokio::task::JoinHandle<Option<String>>;

impl Hub {
    /// The worktree that has `pr`'s branch, brought up to it, or a new one beside the main
    /// checkout. `ahead` is its fetch, when one is under way.
    async fn place(
        &self,
        root: &Path,
        pr: &Pr,
        ahead: Option<Ahead>,
        say: &Say,
    ) -> anyhow::Result<Placed> {
        let branch = &pr.head.name;
        let local_branch = &pr.local_branch(&self.repo);
        let main = main_checkout(root).await;
        let list = worktrees(root, &main, branch).await;
        let on_forge = |sha| on_github(&self.api, &self.repo, sha);
        let had = worktree_with(&list, local_branch, &format!("pr-{}", pr.number));
        let placed = if let Some(path) = had {
            let step = Step::start(say, "Looking for new commits");
            // Two fetches of one pull request at once would each hold the other's ref.
            if commit_at(&path, "HEAD^{commit}").await != pr.head.sha {
                if let Some(ahead) = ahead {
                    let _ = ahead.await;
                }
            }
            let from = format!("refs/pull/{}/head", pr.number);
            let want = Some(pr.head.sha.as_str());
            let (behind, tip) = tokio::join!(
                reuse(&path, &self.origin, pr.number, &from, want, on_forge),
                tip(&self.api, &self.repo, &pr.base.name)
            );
            fetch_base(&path, &self.origin, &pr.base.name, tip.as_deref()).await;
            step.done(&folder(&path));
            Placed {
                reused: !is_own(&path, &main, branch),
                path,
                behind,
            }
        } else {
            let into = free_worktree(&main, branch, &list);
            let step = Step::start(say, "Fetching its commits");
            // Yours, or fetched by you: nothing to wait for.
            let is_here = !commit_at(root, &format!("{}^{{commit}}", pr.head.sha))
                .await
                .is_empty();
            let (came_with, ahead) = match ahead {
                Some(ahead) if !is_here => (ahead.await.ok().flatten(), None),
                ahead => (None, ahead),
            };
            let has_base = fetch_head(root, &self.origin, pr).await?
                || came_with.as_deref() == Some(&pr.base.name);
            step.done("");
            let step = Step::start(say, "Checking it out");
            let base = async {
                if !has_base {
                    self.fetch_base(root, pr, ahead).await;
                }
            };
            let (checked_out, ()) =
                tokio::join!(check_out(root, &into, pr, local_branch, on_forge), base);
            checked_out?;
            step.done(&folder(&into));
            Placed {
                path: into,
                behind: None,
                reused: false,
            }
        };
        crate::packages::link(&main, &placed.path).await;
        Ok(placed)
    }

    /// `fetch_base` of `pr`'s own, once GitHub has said where it is. One that moved may be on its
    /// way with `ahead`: two fetches at once would each hold the other's ref.
    async fn fetch_base(&self, path: &Path, pr: &Pr, ahead: Option<Ahead>) {
        let base = &pr.base.name;
        let tip = tip(&self.api, &self.repo, base).await;
        if let Some(ahead) = ahead {
            if tip.as_deref() != Some(&commit_at(path, &tracked(base)).await) {
                let _ = ahead.await;
            }
        }
        fetch_base(path, &self.origin, base, tip.as_deref()).await;
    }
}

/// A folder by its own name.
fn folder(path: &Path) -> String {
    path.file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned())
}

/// The ref nit fetches pull request `number`'s head into. What a worktree was last brought to is
/// apart from it, in `refs/nit/pull/<n>`.
fn next_ref(number: u64) -> String {
    format!("refs/nit/next/{number}")
}

async fn is_fetched(root: &Path, number: u64) -> bool {
    git::exists(root, &next_ref(number)).await
}

/// Fetches pull request `number` before it is opened: its row is on show, and opening it is what
/// most often comes next. Only its commits, into refs of nit's own; no folder is made. Nothing
/// happens when nit has them, isn't signed in to GitHub, or your own command checks out.
pub async fn fetch_ahead(root: &Path, number: u64) {
    let Some(remote) = git::origin(root).await else {
        return;
    };
    if git::host_kind(&remote.host) != "github"
        || checkout_command(root, None).is_some()
        || is_fetched(root, number).await
    {
        return;
    }
    if let Some(auth) = token(&remote.host).await {
        fetch_once(root, &Origin::on_github(&remote, &auth), number).await;
    }
}

/// Fetches a pull request nit knows only the number of, and the origin's default branch with it:
/// most are against that, and asking for both takes one connection. Gives the branch it brought.
/// Asked again while it is on its way, it waits for that one.
async fn fetch_once(root: &Path, origin: &Origin, number: u64) -> Option<String> {
    static FETCHING: Turns = LazyLock::new(Mutex::default);
    let _turn = turn(&FETCHING, root, number).await;
    if is_fetched(root, number).await {
        return None;
    }
    let head = format!("+refs/pull/{number}/head:{}", next_ref(number));
    // As this clone has it recorded: asking the origin would take another connection.
    let base = git::remote_head(root, "origin")
        .and_then(|name| name.strip_prefix("origin/").map(str::to_owned));
    let with = base
        .as_ref()
        .map(|b| format!("+refs/heads/{b}:refs/remotes/origin/{b}"));
    let refspecs: Vec<&str> = [Some(head.as_str()), with.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let fetched = origin.fetch(root, &refspecs).await;
    base.filter(|_| fetched.is_some_and(|o| o.status.success()))
}

/// Whose turn it is, for work done once at a time on a pull request of a clone.
type Turns = LazyLock<Mutex<HashMap<(PathBuf, u64), Arc<tokio::sync::Mutex<()>>>>>;

async fn turn(turns: &Turns, root: &Path, number: u64) -> tokio::sync::OwnedMutexGuard<()> {
    let this = {
        let mut turns = lock(turns);
        // Only one that is held or waited for is kept.
        turns.retain(|_, t| Arc::strong_count(t) > 1);
        Arc::clone(turns.entry((root.to_owned(), number)).or_default())
    };
    this.lock_owned().await
}

/// Has `pr`'s head in this clone, fetched with its base unless it was fetched ahead. `true` when
/// that brought the base too.
async fn fetch_head(root: &Path, origin: &Origin, pr: &Pr) -> anyhow::Result<bool> {
    let next = next_ref(pr.number);
    if commit_at(root, &format!("{next}^{{commit}}")).await == pr.head.sha {
        return Ok(false);
    }
    // In this clone already, by your own fetch or because the commits are yours.
    let kept = git::run(
        root,
        ["update-ref", &next, &format!("{}^{{commit}}", pr.head.sha)],
    )
    .await;
    if kept.is_some_and(|o| o.status.success()) {
        return Ok(false);
    }
    let base = &pr.base.name;
    let from = format!("refs/pull/{}/head", pr.number);
    let head = format!("+{from}:{next}");
    let with = format!("+refs/heads/{base}:refs/remotes/origin/{base}");
    let both = origin.fetch(root, &[&head, &with]).await;
    if both.is_some_and(|o| o.status.success()) {
        return Ok(true);
    }
    // A base branch that is gone takes the head's fetch down with it.
    fetched(origin.fetch(root, &[&head]).await, &from)?;
    Ok(false)
}

/// A fetch of the pull request's ref `from`, as an explained failure when it wasn't there.
fn fetched(out: Option<std::process::Output>, from: &str) -> anyhow::Result<()> {
    if let Some(o) = out.as_ref().filter(|o| !o.status.success()) {
        if String::from_utf8_lossy(&o.stderr).contains("couldn't find remote ref") {
            return Err(explained(
                format!("The origin has no {from}"),
                Some("That is where the host keeps the pull request's commits, and there is none with this number.".into()),
                "Check the number, or pass the pull request's URL.",
            ));
        }
    }
    git_ok(out, "fetch")
}

/// The pull request by git alone, with no word from the host's API: its head fetched from the
/// ref the host keeps it at, as branch `pr-<n>` in a worktree of its own, against the origin's
/// default branch. `web` is the repository's page, for a checkout command's `NIT_URL`.
async fn by_git(
    root: &Path,
    kind: &str,
    web: &str,
    number: u64,
    command: Option<config::Configured>,
    say: &Say,
) -> anyhow::Result<Opened> {
    let what = named(kind, number);
    let Some(from) = pull_ref(kind, number) else {
        return Err(explained(
            "Bitbucket has no ref to fetch a pull request from",
            Some(format!(
                "Without an API, nit fetches a {what}'s commits by git from the ref the host keeps them at. GitHub, GitLab and Gitea keep one; Bitbucket Cloud doesn't."
            )),
            "Check its branch out (`git fetch origin && git switch <branch>`) and run nit there.",
        ));
    };
    let local = format!("pr-{number}");
    let never = |_: String| async { false };
    let origin = Origin::default();
    let mut behind = None;
    let mut reused = false;
    let path = if let Some(command) = command {
        let url = match kind {
            "gitlab" => format!("{web}/-/merge_requests/{number}"),
            "gitea" => format!("{web}/pulls/{number}"),
            _ => format!("{web}/pull/{number}"),
        };
        let env = [
            ("NIT_PR", number.to_string()),
            ("NIT_BRANCH", local.clone()),
            ("NIT_URL", url),
            ("NIT_REPO_ROOT", root.display().to_string()),
        ];
        run_checkout_command(root, &command, &env).await?
    } else {
        let main = main_checkout(root).await;
        let list = worktrees(root, &main, &local).await;
        let path = if let Some(path) = worktree_with(&list, &local, &local) {
            let step = Step::start(say, "Looking for new commits");
            behind = reuse(&path, &origin, number, &from, None, never).await;
            step.done(&folder(&path));
            reused = !is_own(&path, &main, &local);
            path
        } else {
            let into = free_worktree(&main, &local, &list);
            let step = Step::start(say, "Fetching its commits");
            let head = format!("+{from}:{}", next_ref(number));
            term::try_task(
                &format!("Fetching {what} by git"),
                async { fetched(origin.fetch(root, &[&head]).await, &from) },
                |()| format!("Fetched {what}"),
            )
            .await?;
            step.done("");
            let step = Step::start(say, "Checking it out");
            pull_into(root, &into, number, &never).await?;
            step.done(&folder(&into));
            into
        };
        crate::packages::link(&main, &path).await;
        path
    };
    let base_name = git::default_branch(&path).await;
    fetch_base(&path, &origin, &base_name, None).await;
    let base = format!("origin/{base_name}");
    if commit_at(&path, &format!("{base}^{{commit}}"))
        .await
        .is_empty()
    {
        return Err(explained(
            format!("Couldn't tell which branch the {what} is against"),
            Some(format!(
                "nit didn't ask the host, and the origin's default branch ({base_name}) couldn't be fetched."
            )),
            format!(
                "Run `nit <base>` in {}, naming the branch it is against.",
                term::tilde(&path)
            ),
        ));
    }
    let mut title = what;
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(Opened {
        path,
        base,
        base_name,
        head: local,
        number,
        title,
        behind,
        reused,
        base_assumed: true,
    })
}

/// Where GitHub has the branch `name`, when it says.
async fn tip(api: &Api, repo: &str, name: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Ref {
        object: Object,
    }
    #[derive(Deserialize)]
    struct Object {
        sha: String,
    }
    let branch = format!("/repos/{repo}/git/ref/heads/{name}");
    api.get::<Ref>(&branch, &[])
        .await
        .ok()
        .map(|r| r.object.sha)
}

/// The commit `name` is in the checkout at `path`; empty when it has none.
async fn commit_at(path: &Path, name: &str) -> String {
    git::out(path, ["rev-parse", "--verify", "--quiet", name]).await
}

/// The commit this clone has the origin's `base` at, as git names it.
fn tracked(base: &str) -> String {
    format!("refs/remotes/origin/{base}^{{commit}}")
}

/// Fetches `origin/<base>`, unless it is already where GitHub says the branch is (`tip`): an old
/// base would diff against the wrong commits, and a fetch that brings nothing still takes
/// seconds to connect. Failing to fetch it is not worth stopping for. The refspec is spelled out:
/// a single-branch clone's own would leave `origin/<base>` where it was.
async fn fetch_base(path: &Path, origin: &Origin, base: &str, tip: Option<&str>) {
    let have = commit_at(path, &tracked(base)).await;
    if tip.is_some_and(|tip| tip == have) {
        return;
    }
    let refspec = format!("+refs/heads/{base}:refs/remotes/origin/{base}");
    let _ = origin.fetch(path, &[&refspec]).await;
}

/// Uses the worktree that already has pull request `number`, brought up to its head when that
/// loses nothing: fetched from the origin's `from`, and `want` when the host named the head.
/// Gives why it was left behind, when it was.
async fn reuse<F, Fut>(
    path: &Path,
    origin: &Origin,
    number: u64,
    from: &str,
    want: Option<&str>,
    on_forge: F,
) -> Option<String>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = bool>,
{
    term::step(&format!("using the worktree at {}", term::tilde(path)));
    // Already on the head the host names: there is nothing to fetch.
    if want.is_some() && want == Some(commit_at(path, "HEAD^{commit}").await.as_str()) {
        return None;
    }
    match bring_up(path, origin, number, from, want, on_forge).await {
        Brought::Current => None,
        Brought::Moved(to) => {
            term::step(&format!("moved it to the pull request's head, {to}"));
            None
        }
        Brought::Left(why) => {
            term::warn(&why);
            Some(why)
        }
    }
}

/// Whether GitHub has commit `sha`. One it has is the pull request's, not yours: a rewrite left
/// it behind.
async fn on_github(api: &Api, repo: &str, sha: String) -> bool {
    let commit = format!("/repos/{repo}/commits/{sha}");
    api.get::<serde::de::IgnoredAny>(&commit, &[]).await.is_ok()
}

/// What became of a worktree that already had the pull request.
#[derive(Debug, PartialEq, Eq)]
enum Brought {
    /// It is on the pull request's head.
    Current,
    /// It was behind and is on the head now (its short id).
    Moved(String),
    /// It is behind and was left as it is: why, for the reviewer.
    Left(String),
}

/// Brings the worktree at `path` up to pull request `number`'s head (the origin's ref `from`;
/// `want` when the forge named the head), when that loses nothing: it has no changes of yours,
/// and no commit of yours (one the pull request had when nit last fetched it, or that `on_forge`
/// says the forge has, is the pull request's own, left behind by a rewrite). Otherwise it is
/// left as it is, and the reason is the reviewer's to read.
async fn bring_up<F, Fut>(
    path: &Path,
    origin: &Origin,
    number: u64,
    from: &str,
    want: Option<&str>,
    on_forge: F,
) -> Brought
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = bool>,
{
    let left = |why: &str| {
        Brought::Left(format!(
            "The checkout at {} is behind pull request #{number} and was left as it is: {why}",
            term::tilde(path)
        ))
    };
    // The host keeps the head at `from`, whatever became of the branch or its fork.
    // Fetched into a ref of nit's own: FETCH_HEAD is whatever the last fetch here brought. The
    // head the worktree was last brought to stays in `pull` until it is brought to this one:
    // what it has from there is the pull request's, however often this is tried.
    let pull = format!("refs/nit/pull/{number}");
    let next = next_ref(number);
    let before = commit_at(path, &format!("{pull}^{{commit}}")).await;
    let next_commit = async || commit_at(path, &format!("{next}^{{commit}}")).await;
    // Fetched ahead, or by another review of it: there is nothing to ask for.
    let has = want.is_some() && want == Some(next_commit().await.as_str());
    let refspec = format!("+{from}:{next}");
    if !has
        && !origin
            .fetch(path, &[&refspec])
            .await
            .is_some_and(|o| o.status.success())
    {
        return Brought::Left(format!(
            "Couldn't fetch pull request #{number}'s head, so the checkout at {} may be behind it.",
            term::tilde(path)
        ));
    }
    let (head, theirs) = (commit_at(path, "HEAD^{commit}").await, next_commit().await);
    if head.is_empty() || theirs.is_empty() {
        return left("git couldn't read its commits.");
    }
    if want.is_some_and(|want| want != theirs) {
        return left("the pull request changed while nit fetched it. Refresh to try again.");
    }
    if head == theirs {
        let _ = git::run(path, ["update-ref", &pull, &theirs]).await;
        return Brought::Current;
    }
    if !git::out(path, ["status", "--porcelain"]).await.is_empty() {
        return left("it has changes of your own. Commit or put them aside, then refresh.");
    }
    // Commits here that neither the new head nor anything fetched from a remote has.
    let mut own = vec!["rev-list", "--count", "HEAD", "--not", &theirs, "--remotes"];
    if !before.is_empty() {
        own.push(&before);
    }
    let own = git::out(path, own).await.parse::<u64>().unwrap_or(1);
    if own > 0 && !on_forge(head.clone()).await {
        return left("it has commits of your own. Push them or move them aside, then refresh.");
    }
    // Refuses, and changes nothing, where a file of yours would be written over.
    let moved = git::run(path, ["reset", "--quiet", "--keep", &theirs]).await;
    if !moved.is_some_and(|o| o.status.success()) {
        return left("git couldn't move it to the new head.");
    }
    let _ = git::run(path, ["update-ref", &pull, &theirs]).await;
    Brought::Moved(theirs.chars().take(7).collect())
}

/// The pull request from GitHub, shown as a step: its branches and whether it has ended.
async fn find_pr(api: &Api, repo: &str, number: u64) -> anyhow::Result<Pr> {
    term::try_task(
        &format!("Finding pull request #{number}"),
        async {
            api.get(&format!("/repos/{repo}/pulls/{number}"), &[])
                .await
                .map_err(|e| match e {
                    ApiError::Http { status: 404, .. } => explained(
                        format!("There's no pull request #{number} in {repo}"),
                        None,
                        "Check the number, or pass the pull request's URL.",
                    ),
                    e => anyhow::Error::new(e),
                })
        },
        |p: &Pr| {
            let ended = if p.merged_at.is_some() {
                c::dim("  merged")
            } else if p.state == "closed" {
                c::dim("  closed")
            } else {
                String::new()
            };
            format!("PR #{}  {} → {}{ended}", p.number, p.head.name, p.base.name)
        },
    )
    .await
}

/// The checkout command for this checkout: the one the asking run was given, else the one the
/// config layers set (`config.rs`).
fn checkout_command(root: &Path, given: Option<&str>) -> Option<config::Configured> {
    let given = given.filter(|run| !run.trim().is_empty());
    given.map_or_else(
        || config::configured(root, "checkout"),
        |run| {
            Some(config::Configured {
                run: run.to_owned(),
                from: "NIT_COMMANDS_CHECKOUT".to_owned(),
            })
        },
    )
}

/// The user's own checkout command: the last line of its stdout is the directory, for nit (one
/// that isn't absolute is from the repository, where the command ran). Its log (stderr) goes
/// to nit's log, and its last line into the failure, which is all the asking terminal sees.
async fn run_checkout_command(
    root: &Path,
    command: &config::Configured,
    env: &[(&str, String)],
) -> anyhow::Result<PathBuf> {
    term::step(&format!(
        "checking out with {}: {}",
        command.from, command.run
    ));
    let output = tokio::process::Command::new("sh")
        .args(["-c", &command.run])
        .current_dir(root)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .output()
        .await?;
    let said = String::from_utf8_lossy(&output.stderr);
    for line in said.lines() {
        term::step(line);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let last = text.trim().lines().last().unwrap_or_default().trim();
    let dir = root.join(last);
    if output.status.success() && !last.is_empty() && dir.is_dir() {
        return Ok(dir);
    }
    let why = match output.status.code() {
        Some(code) if code != 0 => format!("exited with {code}"),
        None => "was stopped by a signal".to_owned(),
        _ => "didn't print a directory as its last line".to_owned(),
    };
    let its_words = said
        .trim()
        .lines()
        .last()
        .map_or_default(|l| format!(" {l}"));
    Err(explained(
        "Your checkout command didn't check out the pull request",
        Some(format!(
            "{} (from {}) {why}.{its_words}",
            command.run, command.from
        )),
        "Fix it, or clear it in Settings → Commands to use a git worktree.",
    ))
}

/// Refuses to move `local` (pull request `number`'s branch) when it has commits that no remote
/// has, nor the pull request now (nit's `refs/nit/pull/<n>`) or as nit last fetched it
/// (`before`), unless the forge has them (`on_forge`): one it has is the pull request's, left
/// behind by a force-push.
async fn nothing_of_yours_on<F, Fut>(
    root: &Path,
    number: u64,
    local: &str,
    before: &str,
    on_forge: &F,
) -> anyhow::Result<()>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = bool>,
{
    let tip = commit_at(root, &format!("refs/heads/{local}^{{commit}}")).await;
    if tip.is_empty() {
        return Ok(());
    }
    let pull = format!("refs/nit/pull/{number}");
    let mut own = vec!["rev-list", "--count", &tip, "--not", "--remotes", &pull];
    if !before.is_empty() {
        own.push(before);
    }
    let own = git::out(root, own).await.parse::<u64>().unwrap_or(1);
    if own == 0 || on_forge(tip.clone()).await {
        return Ok(());
    }
    Err(explained(
        format!("{local} has commits of your own"),
        Some(format!(
            "Pull request #{number} has moved on, and {own} commit(s) on {local} are on no remote and not in it, so nit left {local} as it is."
        )),
        format!(
            "Keep them on a branch of their own (`git branch -m {local} <name>`) or push them, then try again."
        ),
    ))
}

/// A git command's outcome as an explained failure: `what` names the command.
fn git_ok(out: Option<std::process::Output>, what: &str) -> anyhow::Result<()> {
    match out {
        Some(o) if o.status.success() => Ok(()),
        Some(o) => Err(explained(
            "A git command failed",
            Some(format!(
                "git {what}: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            "Check the repository's state and try again.",
        )),
        None => Err(explained(
            "git isn't installed",
            None,
            "Install git and try again.",
        )),
    }
}

/// Makes a worktree at `into` for `args`: a branch, or a new one and where it starts. git writes
/// its files on as many threads as there are cores: a third off a checkout of ten thousand.
async fn add_worktree(root: &Path, into: &Path, args: &[&str]) -> anyhow::Result<()> {
    let into = into.display().to_string();
    let add = ["-c", "checkout.workers=0", "worktree", "add", &into];
    git_ok(
        git::run(root, [add.as_slice(), args].concat()).await,
        "worktree add",
    )
}

/// Pull request `number` as nit fetched it (`next_ref`), as branch `pr-<n>` in a new worktree at
/// `into`. The branch moves only when that loses nothing of yours.
async fn pull_into<F, Fut>(
    root: &Path,
    into: &Path,
    number: u64,
    on_forge: &F,
) -> anyhow::Result<()>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = bool>,
{
    let local = format!("pr-{number}");
    let pull = format!("refs/nit/pull/{number}");
    let before = commit_at(root, &format!("{pull}^{{commit}}")).await;
    let taken = git::run(root, ["update-ref", &pull, &next_ref(number)]).await;
    git_ok(taken, "update-ref")?;
    nothing_of_yours_on(root, number, &local, &before, on_forge).await?;
    git_ok(
        git::run(root, ["branch", "--no-track", "--force", &local, &pull]).await,
        "branch",
    )?;
    add_worktree(root, into, &[&local]).await
}

/// The built-in checkout: the pull request's head in a new worktree at `into`, on `branch`
/// (`Pr::local_branch`), set up so a push from there updates the pull request. One that has ended
/// is only read: its branch is often gone. `on_forge` says whether the forge has a commit, as for
/// `bring_up`.
async fn check_out<F, Fut>(
    root: &Path,
    into: &Path,
    pr: &Pr,
    branch: &str,
    on_forge: F,
) -> anyhow::Result<()>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = bool>,
{
    let has_ended = pr.state == "closed" || pr.head.repo.is_none();
    let ended = pr.merged_at.as_ref().map_or("closed", |_| "merged");
    term::try_task(
        &format!("Checking out PR #{}", pr.number),
        async {
            let is_ours = branch != format!("pr-{}", pr.number);
            if !has_ended && is_ours {
                if own_branch(root, into, pr, branch).await? {
                    return Ok(());
                }
                term::warn(&format!(
                    "Your {branch} isn't part of the pull request; using the pull request's commits instead"
                ));
            }
            pull_into(root, into, pr.number, &on_forge).await?;
            if !has_ended && !is_ours {
                follow_fork(root, pr, branch).await;
            }
            Ok(())
        },
        |()| {
            let how = if has_ended {
                c::dim(&format!("  ({ended}: from the PR's commits)"))
            } else {
                String::new()
            };
            format!("Checked out into {}{how}", term::tilde(into))
        },
    )
    .await
}

/// Checks out `pr`'s own branch, one of this repository's, as `git switch` would: made at its head,
/// or yours brought up to it. `false`, with nothing changed, when yours has gone another way.
async fn own_branch(root: &Path, into: &Path, pr: &Pr, branch: &str) -> anyhow::Result<bool> {
    let next = next_ref(pr.number);
    let head = commit_at(root, &format!("{next}^{{commit}}")).await;
    let yours = commit_at(root, &format!("refs/heads/{branch}^{{commit}}")).await;
    let is_in = |old: String, new: String| async move {
        git::run(root, ["merge-base", "--is-ancestor", &old, &new])
            .await
            .is_some_and(|o| o.status.success())
    };
    if yours.is_empty() {
        add_worktree(root, into, &["--no-track", "-b", branch, &next]).await?;
    } else if is_in(yours.clone(), head.clone()).await {
        let forward = ["branch", "--no-track", "--force", branch, &next];
        git_ok(git::run(root, forward).await, "branch")?;
        add_worktree(root, into, &[branch]).await?;
    } else if is_in(head.clone(), yours).await {
        // Commits you haven't pushed yet, on top of it.
        add_worktree(root, into, &[branch]).await?;
    } else {
        return Ok(false);
    }
    // The branch is where the pull request's head is: a fetch of it would say so.
    let tracking = format!("refs/remotes/origin/{branch}");
    let _ = git::run(root, ["update-ref", &tracking, &head]).await;
    follow(root, branch, "origin", &format!("refs/heads/{branch}")).await;
    Ok(true)
}

/// Sets `branch` to pull from a fork's pull request, and to push to it where you may.
async fn follow_fork(root: &Path, pr: &Pr, branch: &str) {
    let Some(repo) = pr.head.repo.as_ref().filter(|_| pr.maintainer_can_modify) else {
        let from = format!("refs/pull/{}/head", pr.number);
        return follow(root, branch, "origin", &from).await;
    };
    // The way you reach the origin is the way you reach GitHub.
    let origin = git::out(root, ["remote", "get-url", "origin"]).await;
    let is_https = origin.starts_with("https://") || origin.starts_with("http://");
    let url = if is_https {
        &repo.clone_url
    } else {
        &repo.ssh_url
    };
    follow(root, branch, url, &format!("refs/heads/{}", pr.head.name)).await;
    let push = format!("branch.{branch}.pushRemote");
    let _ = git::run(root, ["config", &push, url]).await;
}

/// Has `branch` pull from `merge` on `remote`, unless you set it to follow something.
async fn follow(root: &Path, branch: &str, remote: &str, merge: &str) {
    let key = |name: &str| format!("branch.{branch}.{name}");
    if git::out(root, ["config", "--get", &key("merge")])
        .await
        .is_empty()
    {
        let _ = git::run(root, ["config", &key("remote"), remote]).await;
        let _ = git::run(root, ["config", &key("merge"), merge]).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nit_app::progress::unsaid;

    #[tokio::test]
    async fn a_branch_is_reviewed_in_the_worktree_that_has_it_or_one_of_its_own() {
        use crate::git::tests::{git, repo};
        let dir = repo();
        let main = dir.path().join("app");
        std::fs::rename(dir.path().join(".git"), dir.path().join("keep")).unwrap();
        std::fs::create_dir(&main).unwrap();
        std::fs::rename(dir.path().join("keep"), main.join(".git")).unwrap();
        git(&main, &["checkout", "-q", "--", "."]);
        git(&main, &["branch", "feature/one"]);
        git(&main, &["branch", "taken"]);
        let elsewhere = dir.path().join("agents-own");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                elsewhere.to_str().unwrap(),
                "taken",
            ],
        );

        let (made, reused) = checkout_branch(&main, "feature/one").await.unwrap();
        assert_eq!(
            git::real_of(&made),
            git::real_of(&dir.path().join("app-feature-one"))
        );
        assert!(!reused);
        assert_eq!(git::current_branch(&made).await, "feature/one");
        // Asked again: the same worktree, still nit's own.
        assert_eq!(
            checkout_branch(&main, "feature/one").await.unwrap(),
            (made, false)
        );
        // One that another worktree has: that one, said to be someone's.
        let (found, reused) = checkout_branch(&main, "taken").await.unwrap();
        assert_eq!(git::real_of(&found), git::real_of(&elsewhere));
        assert!(reused);
        // Not a branch, or an option in disguise: refused, nothing run.
        assert!(checkout_branch(&main, "nope").await.is_err());
        assert!(checkout_branch(&main, "--help").await.is_err());
    }

    fn pr(number: u64) -> PrRef {
        PrRef {
            owner: None,
            name: None,
            number,
        }
    }

    #[test]
    fn a_pull_request_is_a_number_a_hash_number_or_its_url() {
        assert_eq!(parse_pr_arg(Some("2227")), Some(pr(2227)));
        assert_eq!(parse_pr_arg(Some("#2227")), Some(pr(2227)));
        assert_eq!(
            parse_pr_arg(Some("https://github.com/acme/app/pull/12/files")),
            Some(PrRef {
                owner: Some("acme".into()),
                name: Some("app".into()),
                number: 12
            })
        );
        assert_eq!(
            parse_pr_arg(Some("https://ghe.example.com/team/svc/pull/7")),
            Some(PrRef {
                owner: Some("team".into()),
                name: Some("svc".into()),
                number: 7
            })
        );
        for not in [
            None,
            Some("main"),
            Some("#"),
            Some("12a"),
            Some("https://github.com/acme/app/issues/3"),
        ] {
            assert_eq!(parse_pr_arg(not), None, "{not:?}");
        }
    }

    /// Where the origin of the tests keeps pull request 7.
    const PULL: &str = "refs/pull/7/head";

    /// A worktree that has pull request 7 (as the clone of an origin whose `refs/pull/7/head`
    /// the test moves), and the origin's folder.
    fn checked_out() -> (tempfile::TempDir, PathBuf, PathBuf) {
        use crate::git::tests::git;
        let dir = tempfile::tempdir().unwrap();
        let (origin, tree) = (dir.path().join("origin"), dir.path().join("tree"));
        std::fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        std::fs::write(origin.join("a.txt"), "one\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-qm", "base"]);
        git(&origin, &["update-ref", "refs/pull/7/head", "HEAD"]);
        let (from, to) = (origin.to_str().unwrap(), tree.to_str().unwrap());
        git(dir.path(), &["clone", "-q", from, to]);
        (dir, origin, tree)
    }

    /// A new commit on the origin that changes a.txt, as pull request 7's head.
    fn pushed(origin: &Path, text: &str, amend: bool) -> String {
        use crate::git::tests::git;
        std::fs::write(origin.join("a.txt"), text).unwrap();
        let how: &[&str] = if amend {
            &["commit", "-qa", "--amend", "-m", "rewritten"]
        } else {
            &["commit", "-qam", "more"]
        };
        git(origin, how);
        git(origin, &["update-ref", "refs/pull/7/head", "HEAD"]);
        git(origin, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    #[tokio::test]
    async fn the_base_is_fetched_only_when_github_has_it_somewhere_else() {
        let (_dir, origin, tree) = checked_out();
        let base = || commit_at(&tree, "refs/remotes/origin/main^{commit}");
        let was = base().await;
        assert_eq!(commit_at(&tree, "HEAD^{commit}").await, was);
        let now = pushed(&origin, "two\n", false);

        // GitHub names the commit the checkout has: nothing is fetched.
        fetch_base(&tree, &Origin::default(), "main", Some(&was)).await;
        assert_eq!(base().await, was);
        // It names another, or says nothing: the base is fetched.
        fetch_base(&tree, &Origin::default(), "main", Some(&now)).await;
        assert_eq!(base().await, now);
        let later = pushed(&origin, "three\n", false);
        fetch_base(&tree, &Origin::default(), "main", None).await;
        assert_eq!(base().await, later);
        // A clone that fetches only another branch still gets the base.
        let only = "+refs/heads/other:refs/remotes/origin/other";
        crate::git::tests::git(&tree, &["config", "remote.origin.fetch", only]);
        let last = pushed(&origin, "four\n", false);
        fetch_base(&tree, &Origin::default(), "main", None).await;
        assert_eq!(base().await, last);
    }

    #[tokio::test]
    async fn a_worktree_behind_its_pull_request_is_moved_when_nothing_of_yours_is_lost() {
        use crate::git::tests::git;
        let (_dir, origin, tree) = checked_out();
        let never = |_: String| async { false };
        let read = || std::fs::read_to_string(tree.join("a.txt")).unwrap();
        let base = commit_at(&tree, "HEAD^{commit}").await;
        assert_eq!(
            bring_up(&tree, &Origin::default(), 7, PULL, Some(&base), never).await,
            Brought::Current
        );

        // New commits: the worktree follows, but only to the head GitHub named.
        let head = pushed(&origin, "two\n", false);
        // GitHub named the head from before a push that landed while nit fetched.
        git(&tree, &["update-ref", "-d", "refs/nit/next/7"]);
        let stale = bring_up(&tree, &Origin::default(), 7, PULL, Some(&base), never).await;
        assert!(
            matches!(&stale, Brought::Left(why) if why.contains("changed while")),
            "{stale:?}"
        );
        let moved = bring_up(&tree, &Origin::default(), 7, PULL, Some(&head), never).await;
        assert_eq!(moved, Brought::Moved(head[..7].to_owned()));
        assert_eq!(read(), "two\n");

        // A rewrite: the commit it is on was the pull request's head when nit last fetched
        // it, so it follows with no word from the host, however often it is tried.
        git(&origin, &["reset", "-q", "--hard", "HEAD~1"]);
        let head = pushed(&origin, "rewritten\n", false);
        std::fs::write(tree.join("a.txt"), "mine\n").unwrap();
        let dirty = bring_up(&tree, &Origin::default(), 7, PULL, None, never).await;
        assert!(
            matches!(&dirty, Brought::Left(why) if why.contains("changes of your own")),
            "{dirty:?}"
        );
        git(&tree, &["checkout", "-q", "--", "a.txt"]);
        assert_eq!(
            bring_up(&tree, &Origin::default(), 7, PULL, None, never).await,
            Brought::Moved(head[..7].to_owned())
        );
        assert_eq!(read(), "rewritten\n");

        // A commit of your own on top stays, unless the host has it.
        git(&tree, &["commit", "-q", "--allow-empty", "-m", "mine"]);
        git(&origin, &["reset", "-q", "--hard", "HEAD~1"]);
        let head = pushed(&origin, "again\n", false);
        let yours = bring_up(&tree, &Origin::default(), 7, PULL, Some(&head), never).await;
        assert!(
            matches!(&yours, Brought::Left(why) if why.contains("commits of your own")),
            "{yours:?}"
        );
        let on_github = |_: String| async { true };
        assert_eq!(
            bring_up(&tree, &Origin::default(), 7, PULL, Some(&head), on_github).await,
            Brought::Moved(head[..7].to_owned())
        );
        assert_eq!(read(), "again\n");

        // Changes of your own are never written over.
        let head = pushed(&origin, "three\n", false);
        std::fs::write(tree.join("a.txt"), "mine\n").unwrap();
        let dirty = bring_up(&tree, &Origin::default(), 7, PULL, Some(&head), on_github).await;
        assert!(
            matches!(&dirty, Brought::Left(why) if why.contains("changes of your own")),
            "{dirty:?}"
        );
        assert_eq!(read(), "mine\n");
    }

    /// The server runs the checkout, in its own environment: the command a run was given
    /// comes with the request, and is the one used.
    #[tokio::test]
    async fn the_checkout_command_a_run_was_given_is_used_and_its_directory_is_from_the_repo() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("tree")).unwrap();
        let given = checkout_command(root, Some("echo tree")).unwrap();
        assert_eq!(given.from, "NIT_COMMANDS_CHECKOUT");
        let path = run_checkout_command(root, &given, &[]).await.unwrap();
        assert_eq!(path, root.join("tree"));
        // What the command said on its way to failing reaches whoever asked.
        let fails = checkout_command(root, Some("echo no such pull request >&2; exit 3")).unwrap();
        let why = run_checkout_command(root, &fails, &[]).await.unwrap_err();
        let detail = why.downcast_ref::<term::NitError>().unwrap().detail.clone();
        let detail = detail.unwrap();
        assert!(detail.contains("exited with 3"), "{detail}");
        assert!(detail.contains("no such pull request"), "{detail}");
    }

    /// Pull request 7's head, as nit has it before it checks out.
    async fn fetch_next(tree: &Path) {
        let head = "+refs/pull/7/head:refs/nit/next/7";
        let out = Origin::default().fetch(tree, &[head]).await;
        fetched(out, "refs/pull/7/head").unwrap();
    }

    fn a_pr(full_name: Option<&str>) -> Pr {
        Pr {
            number: 4,
            title: String::new(),
            state: "open".into(),
            html_url: String::new(),
            merged_at: None,
            head: Head {
                name: "main".into(),
                sha: String::new(),
                repo: full_name.map(|n| HeadRepo {
                    full_name: n.into(),
                    clone_url: format!("https://github.com/{n}.git"),
                    ssh_url: format!("git@github.com:{n}.git"),
                }),
            },
            base: BaseRef {
                name: "main".into(),
            },
            maintainer_can_modify: false,
        }
    }

    #[tokio::test]
    async fn a_pr_branch_with_commits_of_your_own_is_not_written_over() {
        use crate::git::tests::git;
        let (dir, origin, tree) = checked_out();
        pushed(&origin, "two\n", false);
        git(&tree, &["checkout", "-q", "-b", "pr-7"]);
        std::fs::write(tree.join("a.txt"), "mine\n").unwrap();
        git(&tree, &["commit", "-qam", "mine"]);
        git(&tree, &["checkout", "-q", "main"]);
        let mine = git(&tree, &["rev-parse", "pr-7"]);
        let mut pr = a_pr(None);
        pr.number = 7;
        let into = dir.path().join("pr");
        let never = |_: String| async { false };
        fetch_next(&tree).await;
        let out = check_out(&tree, &into, &pr, "pr-7", never).await;
        let why = out.unwrap_err();
        let why = why.downcast_ref::<term::NitError>().unwrap();
        assert!(why.title.contains("pr-7"), "{}", why.title);
        assert!(why.hint.as_ref().unwrap().contains("git branch -m pr-7"));
        assert_eq!(git(&tree, &["rev-parse", "pr-7"]), mine);
        assert!(!into.exists());

        git(&tree, &["branch", "-qD", "pr-7"]);
        fetch_next(&tree).await;
        let out = check_out(&tree, &into, &pr, "pr-7", never).await;
        assert!(out.is_ok(), "{out:?}");
        assert_eq!(
            std::fs::read_to_string(into.join("a.txt")).unwrap(),
            "two\n"
        );
    }

    #[tokio::test]
    async fn an_untouched_pr_branch_follows_a_force_push() {
        use crate::git::tests::git;
        let (dir, origin, tree) = checked_out();
        let mut pr = a_pr(None);
        pr.number = 7;
        let into = dir.path().join("pr");
        let never = |_: String| async { false };
        pushed(&origin, "two\n", false);
        fetch_next(&tree).await;
        let out = check_out(&tree, &into, &pr, "pr-7", never).await;
        assert!(out.is_ok(), "{out:?}");
        git(&tree, &["worktree", "remove", into.to_str().unwrap()]);

        let head = pushed(&origin, "rewritten\n", true);
        fetch_next(&tree).await;
        let out = check_out(&tree, &into, &pr, "pr-7", never).await;
        assert!(out.is_ok(), "{out:?}");
        assert_eq!(git(&tree, &["rev-parse", "pr-7"]).trim(), head);
        assert_eq!(
            std::fs::read_to_string(into.join("a.txt")).unwrap(),
            "rewritten\n"
        );
    }

    /// The origin's branch `feat` as pull request 7, and what nit has of it: an open one of this
    /// repository's own.
    async fn own(origin: &Path, tree: &Path, text: &str, amend: bool) -> (Pr, String) {
        let head = pushed(origin, text, amend);
        fetch_next(tree).await;
        let mut pr = a_pr(Some("acme/shop"));
        pr.number = 7;
        pr.head.name = "feat".into();
        pr.head.sha.clone_from(&head);
        (pr, head)
    }

    #[tokio::test]
    async fn its_own_branch_is_checked_out_once_and_set_to_push_to_the_origin() {
        use crate::git::tests::git;
        let (dir, origin, tree) = checked_out();
        let into = dir.path().join("pr");
        let never = |_: String| async { false };
        let (pr, head) = own(&origin, &tree, "two\n", false).await;
        check_out(&tree, &into, &pr, "feat", never).await.unwrap();
        assert_eq!(git(&into, &["rev-parse", "HEAD"]).trim(), head);
        assert_eq!(git::current_branch(&into).await, "feat");
        let set = |name: &str| git(&into, &["config", &format!("branch.feat.{name}")]);
        assert_eq!(set("remote").trim(), "origin");
        assert_eq!(set("merge").trim(), "refs/heads/feat");
        // Where a fetch of the branch would put it: nothing is ahead or behind.
        assert_eq!(commit_at(&tree, "refs/remotes/origin/feat").await, head);

        // Yours is behind: brought up to it.
        git(&tree, &["worktree", "remove", into.to_str().unwrap()]);
        let (pr, head) = own(&origin, &tree, "three\n", false).await;
        check_out(&tree, &into, &pr, "feat", never).await.unwrap();
        assert_eq!(git(&into, &["rev-parse", "HEAD"]).trim(), head);

        // Yours has a commit you haven't pushed: it stays, and is what you see.
        std::fs::write(into.join("a.txt"), "mine\n").unwrap();
        git(&into, &["commit", "-qam", "mine"]);
        let mine = git(&into, &["rev-parse", "HEAD"]);
        git(&tree, &["worktree", "remove", into.to_str().unwrap()]);
        check_out(&tree, &into, &pr, "feat", never).await.unwrap();
        assert_eq!(git(&into, &["rev-parse", "HEAD"]), mine);

        // Yours went another way: it is left alone, and the pull request's commits are used.
        git(&tree, &["worktree", "remove", into.to_str().unwrap()]);
        let (pr, head) = own(&origin, &tree, "rewritten\n", true).await;
        check_out(&tree, &into, &pr, "feat", never).await.unwrap();
        assert_eq!(git(&tree, &["rev-parse", "feat"]), mine);
        assert_eq!(git::current_branch(&into).await, "pr-7");
        assert_eq!(git(&into, &["rev-parse", "HEAD"]).trim(), head);
    }

    #[tokio::test]
    async fn a_forks_pull_request_pushes_to_the_fork_only_where_you_may() {
        use crate::git::tests::git;
        let (dir, origin, tree) = checked_out();
        let into = dir.path().join("pr");
        let never = |_: String| async { false };
        let (mut pr, _) = own(&origin, &tree, "two\n", false).await;
        let set = |name: &str| {
            let key = format!("branch.pr-7.{name}");
            let tree = tree.clone();
            async move { git::out(&tree, ["config", "--get", &key]).await }
        };
        check_out(&tree, &into, &pr, "pr-7", never).await.unwrap();
        assert_eq!(set("remote").await, "origin");
        assert_eq!(set("merge").await, "refs/pull/7/head");
        assert_eq!(set("pushRemote").await, "");

        git(&tree, &["worktree", "remove", into.to_str().unwrap()]);
        git(&tree, &["branch", "-qD", "pr-7"]);
        pr.maintainer_can_modify = true;
        check_out(&tree, &into, &pr, "pr-7", never).await.unwrap();
        // The origin isn't over HTTPS here, so the fork isn't either.
        assert_eq!(set("pushRemote").await, "git@github.com:acme/shop.git");
        assert_eq!(set("merge").await, "refs/heads/feat");
    }

    #[tokio::test]
    async fn a_first_open_fetches_the_head_and_the_base_together_and_never_twice() {
        use crate::git::tests::git;
        let (_dir, origin, tree) = checked_out();
        let from = Origin::default();
        let was = commit_at(&tree, "refs/remotes/origin/main").await;
        let head = pushed(&origin, "two\n", false);
        let (one, two) = tokio::join!(fetch_once(&tree, &from, 7), fetch_once(&tree, &from, 7));
        assert_eq!([one, two].iter().flatten().collect::<Vec<_>>(), ["main"]);
        assert_eq!(commit_at(&tree, "refs/nit/next/7").await, head);
        assert_ne!(commit_at(&tree, "refs/remotes/origin/main").await, was);

        // GitHub names the head it has: nothing to fetch. It names another: both again.
        let mut pr = a_pr(None);
        pr.number = 7;
        pr.head.sha = head;
        assert!(!fetch_head(&tree, &from, &pr).await.unwrap());
        pr.head.sha = pushed(&origin, "three\n", false);
        assert!(fetch_head(&tree, &from, &pr).await.unwrap());
        assert_eq!(commit_at(&tree, "refs/nit/next/7").await, pr.head.sha);

        // Its commits are here by your own fetch, before nit's: none of its own.
        let yours = pushed(&origin, "yours\n", false);
        git(&tree, &["fetch", "-q", "origin", "refs/pull/7/head"]);
        pr.head.sha.clone_from(&yours);
        assert!(!fetch_head(&tree, &from, &pr).await.unwrap());
        assert_eq!(commit_at(&tree, "refs/nit/next/7").await, yours);

        // Its base is gone from the origin: the head still comes.
        pr.base.name = "deleted".into();
        pr.head.sha = pushed(&origin, "four\n", false);
        assert!(!fetch_head(&tree, &from, &pr).await.unwrap());
        assert_eq!(commit_at(&tree, "refs/nit/next/7").await, pr.head.sha);
        // And one with no such number says so.
        git(&origin, &["update-ref", "-d", "refs/pull/7/head"]);
        pr.head.sha = "0".into();
        let why = fetch_head(&tree, &from, &pr).await.unwrap_err();
        assert!(why.to_string().contains("refs/pull/7/head"), "{why}");
    }

    #[tokio::test]
    async fn a_folder_with_its_name_already_there_is_left_alone_and_the_next_name_used() {
        use crate::git::tests::git;
        let (dir, _origin, app) = hosted("refs/pull/7/head");
        let app = git::real_of(&app);
        let taken = dir.path().join("app-pr-7");
        std::fs::create_dir(&taken).unwrap();
        std::fs::write(taken.join("mine.txt"), "mine\n").unwrap();

        let open = || by_git(&app, "github", "https://h/o/r", 7, None, &unsaid);
        let opened = open().await.unwrap();
        let next = dir.path().join("app-pr-7-2");
        assert_eq!(git::real_of(&opened.path), git::real_of(&next));
        assert!(taken.join("mine.txt").is_file());
        // Asked again: that one, still nit's own.
        let again = open().await.unwrap();
        assert_eq!((again.path, again.reused), (opened.path, false));

        // One made for the pull request that was cut off before its commits were in.
        git(&app, &["branch", "feat"]);
        let half = dir.path().join("app-feat");
        git(
            &app,
            &["worktree", "add", "-q", "--detach", half.to_str().unwrap()],
        );
        let (made, reused) = checkout_branch(&app, "feat").await.unwrap();
        assert_eq!(
            git::real_of(&made),
            git::real_of(&dir.path().join("app-feat-2"))
        );
        assert!(!reused);

        // Their folders deleted by hand: git still holds the names, and the branch, until asked.
        std::fs::remove_dir_all(&half).unwrap();
        std::fs::remove_dir_all(&made).unwrap();
        let list = git::out(&app, ["worktree", "list", "--porcelain"]).await;
        let free = free_worktree(&app, "feat", &list);
        assert_eq!(free.file_name().unwrap(), "app-feat-3");
        assert!(!is_own(&dir.path().join("app-feat-x"), &app, "feat"));
        let (again, reused) = checkout_branch(&app, "feat").await.unwrap();
        assert_eq!(git::real_of(&again), git::real_of(&half));
        assert!(!reused);
    }

    /// A clone (`app`) of an origin whose default branch is `trunk`, with a change to a.txt on
    /// another branch as number 7 at `at`: the host's ref for it, with no host and no network.
    fn hosted(at: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        use crate::git::tests::git;
        let dir = tempfile::tempdir().unwrap();
        let (origin, app) = (dir.path().join("origin"), dir.path().join("app"));
        std::fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "trunk"]);
        std::fs::write(origin.join("a.txt"), "one\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-qm", "base"]);
        git(&origin, &["checkout", "-q", "-b", "theirs"]);
        std::fs::write(origin.join("a.txt"), "two\n").unwrap();
        git(&origin, &["commit", "-qam", "change"]);
        git(&origin, &["update-ref", at, "HEAD"]);
        git(&origin, &["checkout", "-q", "trunk"]);
        git(&origin, &["branch", "-qD", "theirs"]);
        let (from, to) = (origin.to_str().unwrap(), app.to_str().unwrap());
        git(dir.path(), &["clone", "-q", from, to]);
        (dir, origin, app)
    }

    #[tokio::test]
    async fn a_pull_request_opens_by_number_with_no_sign_in_against_the_default_branch() {
        use crate::git::tests::git;
        let (dir, origin, app) = hosted("refs/pull/7/head");
        let opened = by_git(&app, "github", "https://h/o/r", 7, None, &unsaid)
            .await
            .unwrap();
        assert_eq!(
            git::real_of(&opened.path),
            git::real_of(&dir.path().join("app-pr-7"))
        );
        assert_eq!(opened.head, "pr-7");
        assert_eq!(opened.title, "Pull request #7");
        // The host wasn't asked for the base: the origin's default branch, said to be assumed.
        assert_eq!(
            (opened.base.as_str(), opened.base_name.as_str()),
            ("origin/trunk", "trunk")
        );
        assert!(opened.base_assumed && !opened.reused && opened.behind.is_none());
        let read = || std::fs::read_to_string(opened.path.join("a.txt")).unwrap();
        assert_eq!(read(), "two\n");
        let changed = git(
            &opened.path,
            &["diff", "--name-only", "origin/trunk...HEAD"],
        );
        assert_eq!(changed.trim(), "a.txt");

        // A refresh after a push to the ref: the same worktree, moved to the new head.
        git(&origin, &["checkout", "-q", "--detach", "refs/pull/7/head"]);
        std::fs::write(origin.join("a.txt"), "three\n").unwrap();
        git(&origin, &["commit", "-qam", "more"]);
        git(&origin, &["update-ref", "refs/pull/7/head", "HEAD"]);
        git(&origin, &["checkout", "-q", "trunk"]);
        let again = by_git(&app, "github", "https://h/o/r", 7, None, &unsaid)
            .await
            .unwrap();
        assert_eq!(again.path, opened.path);
        assert!(again.behind.is_none(), "{:?}", again.behind);
        assert_eq!(read(), "three\n");

        // A number the origin has nothing for is said as that.
        let none = by_git(&app, "github", "https://h/o/r", 8, None, &unsaid)
            .await
            .unwrap_err();
        let none = none.downcast_ref::<term::NitError>().unwrap();
        assert!(none.title.contains("refs/pull/8/head"), "{}", none.title);
    }

    #[tokio::test]
    async fn each_host_keeps_a_pull_request_at_its_own_ref() {
        assert_eq!(pull_ref("github", 7).unwrap(), "refs/pull/7/head");
        assert_eq!(pull_ref("gitea", 7).unwrap(), "refs/pull/7/head");
        assert_eq!(pull_ref("gitlab", 7).unwrap(), "refs/merge-requests/7/head");
        assert_eq!(pull_ref("bitbucket", 7), None);

        let (_dir, _origin, app) = hosted("refs/merge-requests/7/head");
        let opened = by_git(&app, "gitlab", "https://h/o/r", 7, None, &unsaid)
            .await
            .unwrap();
        assert_eq!(opened.title, "Merge request !7");
        let read = std::fs::read_to_string(opened.path.join("a.txt")).unwrap();
        assert_eq!(read, "two\n");
        // Bitbucket keeps no such ref, and is told so before any fetch.
        let none = by_git(&app, "bitbucket", "https://h/o/r", 7, None, &unsaid)
            .await
            .unwrap_err();
        let none = none.downcast_ref::<term::NitError>().unwrap();
        assert!(none.title.contains("Bitbucket"), "{}", none.title);
        assert!(!none.hint.as_ref().unwrap().contains("gh "));
    }

    #[test]
    fn only_a_pull_request_from_this_repository_uses_its_branch_name() {
        let from = a_pr;
        assert_eq!(from(Some("Acme/App")).local_branch("acme/app"), "main");
        assert_eq!(from(Some("fork/app")).local_branch("acme/app"), "pr-4");
        assert_eq!(from(None).local_branch("acme/app"), "pr-4");
    }

    #[test]
    fn branch_names_become_folder_names() {
        assert_eq!(slug("feat/Add OAuth!"), "feat-add-oauth");
        assert_eq!(slug("--x__y--"), "x-y");
    }

    #[test]
    fn an_existing_worktree_is_found_by_its_branch_or_nits_own() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| {
            let p = dir.path().join(name);
            std::fs::create_dir(&p).unwrap();
            p
        };
        let (r, feat, pr) = (at("r"), at("r-feat"), at("r-pr"));
        let list = format!(
            "worktree {}\nHEAD 1\nbranch refs/heads/main\n\nworktree {}\nHEAD 2\nbranch refs/heads/feat\n\nworktree {}\nHEAD 3\nbranch refs/heads/pr-9\n\nworktree {}\nHEAD 4\nbranch refs/heads/old\nprunable gitdir file points to non-existent location\n\nworktree {}\nHEAD 5\nbranch refs/heads/moved",
            r.display(),
            feat.display(),
            pr.display(),
            r.display(),
            dir.path().join("deleted").display(),
        );
        assert_eq!(worktree_with(&list, "feat", "pr-1"), Some(feat));
        assert_eq!(worktree_with(&list, "gone", "pr-9"), Some(pr));
        assert_eq!(
            worktree_with(&list, "feat-2", "pr-2"),
            None,
            "a prefix is not a match"
        );
        assert_eq!(worktree_with(&list, "old", "pr-3"), None, "prunable");
        assert_eq!(worktree_with(&list, "moved", "pr-3"), None, "no folder");
    }
}
