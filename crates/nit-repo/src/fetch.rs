//! Fetching a repository's commits from where its origin is, and the refs nit keeps a pull
//! request's commits in.

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::LazyLock;
use std::time::Duration;

use nit_app::sync::Turns;

use base64::prelude::{Engine, BASE64_STANDARD};

use crate::git::{self, Host, Remote};

/// Where nit fetches from: the origin, as git is set up to reach it, or first straight from GitHub
/// when you are signed in to it.
///
/// An origin over SSH takes about three seconds to connect to, each time; GitHub answers the same
/// fetch over HTTPS in one. Only reading goes this way: a push is git's own, to the origin.
#[derive(Clone, Default)]
pub(crate) struct Origin {
    direct: Option<Direct>,
}

#[derive(Clone)]
struct Direct {
    url: String,
    header: String,
}

impl Origin {
    /// `remote`'s repository on GitHub, read with `token`.
    pub(crate) fn on_github(remote: &Remote, token: &str) -> Self {
        // The browser tests' GitHub has an API and no repositories.
        #[cfg(debug_assertions)]
        if std::env::var_os("NIT_TEST_GITHUB").is_some() {
            return Self::default();
        }
        let sign_in = BASE64_STANDARD.encode(format!("x-access-token:{token}"));
        Self {
            direct: Some(Direct {
                url: remote.clone_url(),
                header: format!("Authorization: Basic {sign_in}"),
            }),
        }
    }

    /// Fetches `refspecs` into `root`; git's own output, or `None` when git can't be started. They
    /// name both sides, so a clone set up to fetch only some branches gets these all the same.
    pub(crate) async fn fetch(&self, root: &Path, refspecs: &[&str]) -> Option<Output> {
        // Told of every branch here, a host takes four or five round trips to find what this clone
        // has: with your place and the origin's own default branch, one.
        let mut tips = Vec::new();
        let default = git::remote_head(root, "origin").map(|name| format!("refs/remotes/{name}"));
        for tip in default.into_iter().chain(["HEAD".to_owned()]) {
            if git::exists(root, &tip).await {
                tips.push(format!("--negotiation-tip={tip}"));
            }
        }
        if let Some(direct) = &self.direct {
            let fetched = direct.fetch(root, &tips, refspecs).await;
            // A sign-in that may not read code, a proxy: git's own way may still work.
            if fetched.as_ref().is_some_and(|o| o.status.success()) {
                return fetched;
            }
        }
        let tips: Vec<&str> = tips.iter().map(String::as_str).collect();
        let quietly = ["fetch", "--quiet", "--no-tags"];
        git::run(root, [&quietly, &*tips, &["origin"], refspecs].concat()).await
    }
}

/// The ref `host` keeps pull request `number`'s head at, for a plain `git fetch`. Bitbucket Cloud
/// keeps none.
#[must_use]
pub(crate) fn head_ref(host: Host, number: u64) -> Option<String> {
    match host {
        Host::GitLab => Some(format!("refs/merge-requests/{number}/head")),
        Host::Bitbucket => None,
        Host::GitHub | Host::Gitea => Some(github_head(number)),
    }
}

/// The ref GitHub (and Gitea) keeps pull request `number`'s head at.
#[must_use]
pub(crate) fn github_head(number: u64) -> String {
    format!("refs/pull/{number}/head")
}

/// The ref nit fetches pull request `number`'s head into. What a worktree was last brought to is
/// apart from it, in [`own_ref`].
pub(crate) fn next_ref(number: u64) -> String {
    format!("refs/nit/next/{number}")
}

/// Where pull request `number`'s worktree was last brought to: what it had, against what is new.
pub(crate) fn own_ref(number: u64) -> String {
    format!("refs/nit/pull/{number}")
}

/// The refspec that brings the origin's `branch` to its remote-tracking ref, whatever branches
/// the clone is set up to fetch.
pub(crate) fn base_refspec(branch: &str) -> String {
    format!("+refs/heads/{branch}:refs/remotes/origin/{branch}")
}

/// Whose turn it is to fetch a pull request of a clone: one fetch at a time each.
static FETCHING: LazyLock<Turns<(PathBuf, u64)>> = LazyLock::new(Turns::default);

/// A turn to fetch pull request `number` of a clone into [`next_ref`]. Two fetches of it at once
/// would each hold the other's ref, so the only way to fetch into it is with a turn.
pub(crate) struct NextFetch {
    root: PathBuf,
    number: u64,
    _turn: tokio::sync::OwnedMutexGuard<()>,
}

impl NextFetch {
    /// The turn, once another fetch of it under way is done.
    pub(crate) async fn wait(root: &Path, number: u64) -> Self {
        let turn = FETCHING.take((root.to_owned(), number)).await;
        Self {
            root: root.to_owned(),
            number,
            _turn: turn,
        }
    }

    /// Fetches the head from the host's ref `from` ([`head_ref`]), and `also` in the same
    /// connection: git's own output, or `None` when git can't be started.
    pub(crate) async fn fetch(&self, origin: &Origin, from: &str, also: &[&str]) -> Option<Output> {
        let into = format!("+{from}:{}", next_ref(self.number));
        origin
            .fetch(&self.root, &[&[into.as_str()], also].concat())
            .await
    }
}

/// Fetches pull request `number`'s head from the host's ref `from` into [`next_ref`], and `also`
/// with it, after another fetch of it under way: git's own output, or `None` when git can't be
/// started.
pub(crate) async fn fetch_next(
    root: &Path,
    origin: &Origin,
    from: &str,
    number: u64,
    also: &[&str],
) -> Option<Output> {
    NextFetch::wait(root, number)
        .await
        .fetch(origin, from, also)
        .await
}

/// [`fetch_next`] without `also`, given up on after `within`: `None` then. git goes on, and keeps
/// the turn until it ends. Killing it instead could leave a `.lock` file that fails every later
/// fetch.
pub(crate) async fn fetch_next_within(
    root: &Path,
    origin: &Origin,
    from: &str,
    number: u64,
    within: Duration,
) -> Option<Output> {
    let (root, origin, from) = (root.to_owned(), origin.clone(), from.to_owned());
    let fetch = tokio::spawn(async move { fetch_next(&root, &origin, &from, number, &[]).await });
    tokio::time::timeout(within, fetch).await.ok()?.ok()?
}

/// The number of settings your environment gives git (`GIT_CONFIG_COUNT`).
fn your_config_count() -> usize {
    std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// What git is given, by the environment, to read `remote` on GitHub with `token`: every fetch,
/// clone and checkout of nit's copy of it (`copies.rs`), the files git fetches on its own included.
pub(crate) fn signed_in(remote: &Remote, token: &str) -> Vec<(String, String)> {
    let Some(direct) = Origin::on_github(remote, token).direct else {
        return Vec::new();
    };
    direct.config(your_config_count())
}

impl Direct {
    async fn fetch(&self, root: &Path, tips: &[String], refspecs: &[&str]) -> Option<Output> {
        git::command(root)
            .args(["fetch", "--quiet", "--no-tags"])
            .args(tips)
            .arg(&self.url)
            .args(refspecs)
            .envs(self.config(your_config_count()))
            .output()
            .await
            .ok()
    }

    /// The settings this fetch has over yours, after the `count` your environment gives git. They
    /// go by the environment: anyone on this computer can read a command's arguments.
    fn config(&self, count: usize) -> Vec<(String, String)> {
        let settings = [
            // An address of your own for GitHub (`url.<base>.insteadOf`) would send it over SSH
            // again; git takes the longest that matches, and this is all of it.
            (format!("url.{}.insteadOf", self.url), self.url.clone()),
            // Empty first: that drops a header of yours for GitHub, and it refuses two.
            (format!("http.{}.extraHeader", self.url), String::new()),
            (
                format!("http.{}.extraHeader", self.url),
                self.header.clone(),
            ),
            // Refused is refused: nothing asks you for a password behind the page.
            ("credential.helper".to_owned(), String::new()),
        ];
        let total = count + settings.len();
        settings
            .into_iter()
            .enumerate()
            .flat_map(|(i, (key, value))| {
                let at = count + i;
                [
                    (format!("GIT_CONFIG_KEY_{at}"), key),
                    (format!("GIT_CONFIG_VALUE_{at}"), value),
                ]
            })
            .chain([("GIT_CONFIG_COUNT".to_owned(), total.to_string())])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::git::tests::git;

    fn repository(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "one"]);
    }

    #[tokio::test]
    async fn a_fetch_goes_straight_to_the_host_past_an_address_of_your_own_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let (theirs, here) = (dir.path().join("theirs"), dir.path().join("here"));
        repository(&theirs);
        repository(&here);
        // Yours sends anything under the folder somewhere there is nothing.
        let under = format!("{}/", dir.path().display());
        git(&here, &["config", "url./nowhere/.insteadOf", &under]);
        let origin = Origin {
            direct: Some(Direct {
                url: theirs.display().to_string(),
                header: "Authorization: Basic x".into(),
            }),
        };
        let fetched = origin.fetch(&here, &["+refs/heads/main:refs/nit/x"]).await;
        assert!(fetched.unwrap().status.success());
        assert!(git::exists(&here, "refs/nit/x").await);
    }

    #[tokio::test]
    async fn a_host_that_refuses_is_asked_the_way_git_is_set_up_to() {
        let dir = tempfile::tempdir().unwrap();
        let (theirs, here) = (dir.path().join("theirs"), dir.path().join("here"));
        repository(&theirs);
        repository(&here);
        git(
            &here,
            &["remote", "add", "origin", theirs.to_str().unwrap()],
        );
        let origin = Origin {
            direct: Some(Direct {
                url: dir.path().join("refused").display().to_string(),
                header: String::new(),
            }),
        };
        let fetched = origin.fetch(&here, &["+refs/heads/main:refs/nit/x"]).await;
        assert!(fetched.unwrap().status.success());
        assert!(git::exists(&here, "refs/nit/x").await);
    }

    /// A fetch given up on goes on until git ends, and keeps its turn until then: another fetch
    /// would write the ref it is still writing.
    #[tokio::test]
    async fn a_fetch_given_up_on_keeps_its_turn_until_git_ends() {
        let dir = tempfile::tempdir().unwrap();
        let (theirs, here) = (dir.path().join("theirs"), dir.path().join("here"));
        repository(&theirs);
        git(&theirs, &["update-ref", "refs/pull/7/head", "HEAD"]);
        repository(&here);
        git(
            &here,
            &["remote", "add", "origin", theirs.to_str().unwrap()],
        );
        // The origin answers only after the fetch is given up on.
        let slow = "sleep 1; git-upload-pack";
        git(&here, &["config", "remote.origin.uploadpack", slow]);
        let from = github_head(7);
        let within = Duration::from_millis(50);
        let gave_up = fetch_next_within(&here, &Origin::default(), &from, 7, within).await;
        assert!(gave_up.is_none());
        let _turn = NextFetch::wait(&here, 7).await;
        assert!(
            git::exists(&here, &next_ref(7)).await,
            "the turn was free while git still fetched"
        );
    }

    #[test]
    fn the_sign_in_is_never_in_the_commands_arguments_and_your_own_settings_stay() {
        let remote = Remote {
            host: "github.com".into(),
            owner: "acme".into(),
            name: "shop".into(),
        };
        let direct = Origin::on_github(&remote, "secret").direct.unwrap();
        assert_eq!(direct.url, "https://github.com/acme/shop.git");
        let config = direct.config(2);
        let named = |name: &str| {
            config
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(named("GIT_CONFIG_COUNT"), Some("6"));
        assert_eq!(named("GIT_CONFIG_KEY_1"), None, "yours, left as it is");
        assert_eq!(
            named("GIT_CONFIG_VALUE_4"),
            Some("Authorization: Basic eC1hY2Nlc3MtdG9rZW46c2VjcmV0")
        );
    }
}
