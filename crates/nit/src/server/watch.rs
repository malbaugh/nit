//! Keeping an open review honest about what changed underneath it, without wasting anything:
//! the pull request is polled only while a page of the review is visible, and the working tree
//! is watched through the OS's file events (`watch_local`, below).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use super::{AppState, Shared};
use nit_app::conf::page::prefs_now;
use nit_app::sync::lock;
use nit_app::types::{CodeChange, LiveEvent};

/// The longest nit waits between looks after errors.
const MOST: Duration = Duration::from_secs(300);

/// Whether nit looks at a pull request whose pages are all hidden, to notify you of what changes:
/// its notifications are on.
fn notifies() -> bool {
    let settings = nit_app::conf::file::ConfigFile::shared()
        .get()
        .config
        .notifications
        .clone();
    crate::notes::allowed(&settings, crate::notes::Kind::PullRequest)
}

/// While every page of a review is hidden, nit looks at its pull request no more often than this,
/// for notifications alone.
const HIDDEN: Duration = Duration::from_mins(2);

/// Whether the pull request is polled: a page of the review is visible, or one is open and its
/// notifications are on (then slowly, `HIDDEN`).
fn polled(s: &AppState) -> bool {
    s.watched.visible.load(Ordering::SeqCst) > 0
        || (s.sockets.load(Ordering::SeqCst) > 0 && notifies())
}

/// A page of this review became visible or hidden, connected or gone: the pull request is polled
/// while one is visible, or while one is open for its notifications, by one poller however many
/// tabs are open.
pub fn on_visibility(s: &Shared) {
    let visible = s.watched.visible.load(Ordering::SeqCst) > 0;
    if visible {
        // A review hidden when its tree changed is checked now.
        s.watched.nudge.notify_one();
        // You may have marked files on GitHub meanwhile.
        super::marks::sync(s, true);
    }
    let mut poller = lock(&s.watched.poller);
    match (polled(s), poller.is_some()) {
        (true, false) => {
            *poller = Some(tokio::spawn(poll_remote(Arc::downgrade(s))).abort_handle());
        }
        (false, true) => {
            if let Some(task) = poller.take() {
                task.abort();
            }
        }
        _ => {}
    }
}

/// `wait`, give or take a tenth, so pollers started together don't stay in step.
fn jitter(wait: Duration) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tenth = wait / 10;
    let spread = u32::try_from(tenth.as_millis()).unwrap_or(u32::MAX).max(1);
    wait.saturating_sub(tenth) + Duration::from_millis(u64::from(nanos % (2 * spread)))
}

/// Looks at the pull request every `pollSeconds` (0: off), slower when GitHub asks or after
/// errors. A changed conversation, state or checks go to the pages as the new GitHub state; a
/// changed head or base, for a pull request opened in its own worktree, as a stale marker.
async fn poll_remote(review: Weak<AppState>) {
    let mut failures = 0u32;
    loop {
        let Some(s) = review.upgrade() else { return };
        // Every page gone, or hidden with its notifications off: this poller ends, and the next
        // page to show starts another.
        if !polled(&s) {
            lock(&s.watched.poller).take();
            return;
        }
        let hidden = s.watched.visible.load(Ordering::SeqCst) == 0;
        let every = prefs_now().poll_seconds;
        if every == 0 {
            drop(s);
            // Off: look again later in case it is turned on.
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        }
        // What the last poller saw is the review's, not this poller's: a push made while no
        // page was visible is a change from that, and is said when one is seen again.
        let tick = {
            let mut seen = s.watched.remote.lock().await;
            s.github.watch(&mut seen).await
        };
        let code_moved = tick.code.is_some();
        if let Some(change) = tick.code.filter(|_| s.pr_review) {
            s.publish(&LiveEvent::Stale { change, seen: None });
        }
        if tick.refresh || code_moved {
            let github = s.github.refreshed().await;
            super::marks::sync(&s, true);
            notify_changes(&s, &github);
            if tick.refresh {
                s.publish(&LiveEvent::Github {
                    github: serde_json::json!(&*github),
                });
            }
        } else if lock(&s.watched.notified).is_none() {
            // The first look: what the next is compared with.
            *lock(&s.watched.notified) = Some(s.github.current(false).await);
        }
        failures = if tick.failed { failures + 1 } else { 0 };
        let base = Duration::from_secs(every)
            .saturating_mul(1 << failures.min(4))
            .min(MOST);
        let base = if hidden { base.max(HIDDEN) } else { base };
        let wait = tick.wait.map_or(base, |asked| asked.max(base));
        drop(s);
        tokio::time::sleep(jitter(wait)).await;
    }
}

/// Notifies you of what changed on the pull request since the last look (`notes::pr_notes`):
/// checks that went red, others' comments, a push. The first look only sets what the next is
/// compared with: nothing from before nit looked is news.
fn notify_changes(s: &AppState, now: &Arc<nit_repo::github::State>) {
    let before = lock(&s.watched.notified).replace(Arc::clone(now));
    let Some(before) = before else { return };
    let label = now.ready().map_or("", |r| r.pr.title.as_str());
    let review = crate::notes::Review { id: &s.id, label };
    for note in crate::notes::pr_notes(&before, now, review) {
        (s.nit.notify)(&note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_stays_within_a_tenth() {
        for _ in 0..50 {
            let j = jitter(Duration::from_secs(30));
            assert!(
                j >= Duration::from_secs(27) && j <= Duration::from_secs(33),
                "{j:?}"
            );
        }
    }
}

// ---------- the working tree

/// How long the tree must be quiet before nit looks: a save, a checkout or a build settles first.
const QUIET: Duration = Duration::from_millis(300);
/// After nit itself writes a file (an applied suggestion), its events are nit's own.
const OWN_WRITES: Duration = Duration::from_secs(2);
/// Without file events (the OS's watch limit was hit), how often a visible review is checked.
const FALLBACK: Duration = Duration::from_secs(30);

/// The repository as the watcher reads it: HEAD, how many commits it moved on from `opened`
/// (`None` when `opened` isn't an ancestor any more: rewritten), and its merge base with `base`.
#[derive(Debug, PartialEq, Eq)]
struct Heads {
    head: String,
    ahead: Option<u64>,
    merge_base: Option<String>,
}

/// `Heads`, read in-process with gix rather than three `git` runs. Blocking; `None` without a
/// repository or a HEAD.
fn heads(root: &std::path::Path, base: &str, opened: &str) -> Option<Heads> {
    let repo = gix::open(root).ok()?;
    let head = repo.head_id().ok()?.detach();
    let ahead = gix::ObjectId::from_hex(opened.as_bytes())
        .ok()
        .filter(|old| matches!(repo.merge_base(*old, head), Ok(Some(m)) if m == *old))
        .and_then(|old| {
            let walk = repo.rev_walk([head]).with_hidden([old]).all().ok()?;
            u64::try_from(walk.flatten().count()).ok()
        });
    let merge_base = repo
        .rev_parse_single(base)
        .ok()
        .and_then(|b| repo.merge_base(b.detach(), head).ok().flatten())
        .map(|m| m.to_string());
    Some(Heads {
        head: head.to_string(),
        ahead,
        merge_base,
    })
}

/// HEAD, and its merge base with `base`; `None` when either can't be read.
pub(crate) async fn where_it_stands(
    root: &std::path::Path,
    base: &str,
) -> Option<(String, String)> {
    let (r, b) = (root.to_owned(), base.to_owned());
    let now = tokio::task::spawn_blocking(move || heads(&r, &b, "")).await;
    let now = now.ok()??;
    Some((now.head, now.merge_base?))
}

/// How the code under review stands against what the page last loaded: new commits or a rewrite
/// on HEAD since the review opened, a base whose merge base moved (a fetch), or a working tree
/// whose patch isn't the one the page has.
pub(crate) async fn local_change(
    root: &std::path::Path,
    base: &str,
    opened_head: &str,
    merge_base: &str,
    served: Option<&str>,
    now: &str,
) -> nit_app::types::CodeChange {
    let mut change = nit_app::types::CodeChange::default();
    let (r, b, o) = (root.to_owned(), base.to_owned(), opened_head.to_owned());
    if let Ok(Some(now)) = tokio::task::spawn_blocking(move || heads(&r, &b, &o)).await {
        if now.head != opened_head {
            match now.ahead {
                Some(n) => change.commits = n,
                None => change.force_pushed = true,
            }
        }
        change.base_moved = now.merge_base.is_some_and(|m| m != merge_base);
    }
    // The page's own diff, from the git program, so the two can't disagree about the patch.
    if !change.any() {
        change.files = served.is_some_and(|served| served != now);
    }
    change
}

/// What the watcher keeps of an open review: the pages' visibility, the pull request as last
/// polled, and the working tree against the patch the page has.
pub struct Watched {
    /// How many connected pages are visible: the pull request is polled only while one is.
    pub visible: std::sync::atomic::AtomicUsize,
    /// The one poller of this review's pull request, while it runs.
    pub poller: std::sync::Mutex<Option<tokio::task::AbortHandle>>,
    /// The pull request as a poller last saw it. Kept here, not by the poller: pollers come
    /// and go with the pages' visibility, and each goes on from what the last one saw.
    pub remote: tokio::sync::Mutex<nit_repo::poll::Watch>,
    /// The pull request's state as it was when nit last looked for what to notify you of: what
    /// the next look's is compared with.
    pub notified: std::sync::Mutex<Option<Arc<nit_repo::github::State>>>,
    /// HEAD when a page last loaded the review: what the branch is compared with.
    pub opened_head: std::sync::Mutex<String>,
    /// The patch the page has and what it was told since.
    pub page: std::sync::Mutex<Page>,
    /// When nit last wrote a file in the tree itself, so its own events don't raise a marker.
    pub own_write: std::sync::Mutex<Option<std::time::Instant>>,
    /// The patch's fingerprint when an AI pass started: once the pass is over, what it left
    /// counts as the page's if the page had this one.
    pub pass_from: std::sync::Mutex<Option<String>>,
    /// The tree may no longer be what the page has: the watcher looks once a page is visible.
    pub unlooked: AtomicBool,
    /// Wakes the working-tree watcher: a page became visible, or a look is due.
    pub nudge: Arc<tokio::sync::Notify>,
    /// The working tree's changes, counted by the watcher.
    pub tree: Arc<super::state::Tree>,
}

impl Watched {
    /// For a review opened at `head`.
    #[must_use]
    pub fn new(head: String) -> Self {
        Self {
            visible: std::sync::atomic::AtomicUsize::new(0),
            poller: std::sync::Mutex::new(None),
            remote: tokio::sync::Mutex::default(),
            notified: std::sync::Mutex::new(None),
            opened_head: std::sync::Mutex::new(head),
            page: std::sync::Mutex::default(),
            own_write: std::sync::Mutex::new(None),
            pass_from: std::sync::Mutex::new(None),
            unlooked: AtomicBool::new(false),
            nudge: Arc::new(tokio::sync::Notify::new()),
            tree: Arc::default(),
        }
    }
}

/// What the page has of the code under review: one value, so what it was told is always about
/// the patch it has.
#[derive(Default)]
pub struct Page {
    /// The fingerprint of the patch it last loaded.
    pub has: Option<String>,
    /// The change since that it was told of ([`LiveEvent::Stale`]).
    pub told: Option<LiveEvent>,
}

impl Page {
    pub fn loaded(&mut self, patch: String) {
        *self = Self {
            has: Some(patch),
            told: None,
        };
    }

    /// nit changed the tree itself, from the patch `before` to `after`: when the page had
    /// `before`, it is taken to have `after`. A page already behind stays behind.
    pub fn nit_wrote(&mut self, before: &str, after: &str) {
        if self.has.as_deref() == Some(before) {
            self.has = Some(after.to_owned());
        }
    }

    fn change(&self) -> Option<&CodeChange> {
        match &self.told {
            Some(LiveEvent::Stale { change, .. }) => Some(change),
            _ => None,
        }
    }

    /// The news of `change`, found by a look that compared the tree with `had`: `None` when the
    /// page knows. `Err` when it loaded another patch meanwhile, so the look says nothing of it.
    fn tell(
        &mut self,
        change: CodeChange,
        seen: u64,
        had: Option<&str>,
    ) -> Result<Option<LiveEvent>, Outdated> {
        if self.has.as_deref() != had {
            return Err(Outdated);
        }
        if self.change() == Some(&change) {
            return Ok(None);
        }
        self.told = Some(LiveEvent::Stale {
            change,
            seen: Some(seen),
        });
        Ok(self.told.clone())
    }
}

/// A look at the tree that compared it with a patch the page no longer has.
#[derive(Debug, PartialEq, Eq)]
struct Outdated;

/// Looks at the working tree now, for a visible review: tells the pages when the code changed,
/// once per change, unless nit is the one changing it (an AI pass, an applied suggestion).
/// Says whether the look counts: not while nit is the one changing it, nor when the page loaded
/// the review meanwhile. Then it must look later.
async fn check_local(s: &AppState) -> bool {
    if s.agent.busy() || lock(&s.watched.own_write).is_some_and(|at| at.elapsed() < OWN_WRITES) {
        return false;
    }
    let opened = lock(&s.watched.opened_head).clone();
    let seen = s.changes_seen();
    // Read now, not the kept one: the change may be a moment old.
    let now = s.files_now().await.rev().to_owned();
    // An AI pass is over: what it left is nit's own change.
    // An edit of yours made during the pass is taken as the pass's; tell them apart by
    // the pass's own files if that matters.
    if let Some(before) = lock(&s.watched.pass_from).take() {
        lock(&s.watched.page).nit_wrote(&before, &now);
    }
    let served = lock(&s.watched.page).has.clone();
    let mut change = local_change(
        &s.root,
        &s.base,
        &opened,
        &s.merge_base(),
        served.as_deref(),
        &now,
    )
    .await;
    if !change.any() {
        return true;
    }
    // Yours already before your agent touched anything: it stays yours to refresh.
    let yours = lock(&s.watched.page)
        .change()
        .is_some_and(|t| t.agent.is_empty());
    if !yours {
        change.agent = s.desk_files().await;
    }
    let told = lock(&s.watched.page).tell(change, seen, served.as_deref());
    if let Ok(Some(news)) = &told {
        s.publish(news);
    }
    told.is_ok()
}

/// Watches the review's working tree and git refs through the OS's file events (`FSEvents`,
/// `inotify`) for as long as the review is open. Events are filtered, debounced, and confirmed
/// against git before a page hears of them; a hidden review is checked when it is next visible.
/// Without file events (the watch limit hit on a huge repository, or a watch that won't start) it
/// checks on a slow timer while visible instead.
pub fn watch_local(s: &Shared) {
    let review = Arc::downgrade(s);
    let root = s.root.clone();
    let tree = Arc::clone(&s.watched.tree);
    let started = tree.starting();
    tokio::spawn(async move {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<std::path::PathBuf>();
        let operation = Arc::new(AtomicBool::new(false));
        // One watch per repository, shared with what keeps its checkout read
        // (`nit_repo::watched`): this review reads its events while it is open.
        let watcher = nit_repo::watched::watch(&root).await;
        if let Some(shared) = &watcher {
            let mut events = shared.subscribe();
            let (shared, counted, stopped) = (
                Arc::clone(shared),
                Arc::clone(&tree),
                Arc::clone(&operation),
            );
            let top = root.clone();
            tokio::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    let path = match events.recv().await {
                        Ok(path) => path,
                        // Fell behind: something changed that wasn't heard here.
                        Err(RecvError::Lagged(_)) => top.clone(),
                        Err(RecvError::Closed) => return,
                    };
                    let sees = shared.filter();
                    // Counted before the quiet wait: the kept patch is stale at once.
                    if sees.changes_patch(&path) {
                        counted.changed();
                    }
                    let is_operation = sees.operation(&path);
                    if is_operation {
                        stopped.store(true, Ordering::SeqCst);
                    }
                    // The review went away: nobody to tell.
                    if (is_operation || sees.matters(&path)) && tx.send(path).is_err() {
                        return;
                    }
                }
            });
        }
        if watcher.is_some() {
            tree.watching();
        }
        drop(started);
        if watcher.is_none() {
            nit_app::term::warn(
                "No file events for this review: nit checks it every 30 seconds while it's open",
            );
        }
        // A page that read the code before the watcher was up may have missed a change since: no
        // event will come for it, so it is looked for once.
        if let Some(s) = review.upgrade() {
            let has_loaded = lock(&s.watched.page).has.is_some();
            s.watched.unlooked.fetch_or(has_loaded, Ordering::SeqCst);
        }
        let mut slow = tokio::time::interval(if watcher.is_some() {
            Duration::from_secs(60)
        } else {
            FALLBACK
        });
        loop {
            let Some(s) = review.upgrade() else { return };
            let nudge = Arc::clone(&s.watched.nudge);
            // A look put off while nit was changing the tree is tried again soon.
            let retry = s.watched.unlooked.load(Ordering::SeqCst)
                && s.watched.visible.load(Ordering::SeqCst) > 0;
            drop(s);
            let is_changed = tokio::select! {
                () = tokio::time::sleep(OWN_WRITES), if retry => false,
                Some(_) = rx.recv() => {
                    // Quiet for a moment first.
                    while tokio::time::timeout(QUIET, rx.recv()).await.is_ok_and(|e| e.is_some()) {}
                    true
                }
                () = nudge.notified() => false,
                _ = slow.tick() => {
                    // Without events, the timer is the event; with them, it only notices the
                    // review has gone.
                    if watcher.is_none() {
                        tree.changed();
                    }
                    watcher.is_none()
                }
            };
            let Some(s) = review.upgrade() else { return };
            if operation.swap(false, Ordering::SeqCst) {
                s.publish(&LiveEvent::Conflicts);
            }
            s.watched.unlooked.fetch_or(is_changed, Ordering::SeqCst);
            // Taken before the look: what comes during it is looked for after.
            if s.watched.visible.load(Ordering::SeqCst) > 0
                && s.watched.unlooked.swap(false, Ordering::SeqCst)
                && !check_local(&s).await
            {
                s.watched.unlooked.store(true, Ordering::SeqCst);
            }
        }
    });
}

#[cfg(test)]
mod local_tests {
    use std::path::Path;
    use std::process::Command;

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap()
                .status
                .success(),
            "git {args:?}"
        );
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        git(d, &["init", "-q", "-b", "main"]);
        git(d, &["config", "user.email", "t@t"]);
        git(d, &["config", "user.name", "t"]);
        std::fs::write(d.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(d.join("a.rs"), "fn a() {}\n").unwrap();
        git(d, &["add", "-A"]);
        git(d, &["commit", "-qm", "base"]);
        dir
    }

    /// `heads` as the `git` program answers it, for comparing.
    fn heads_by_git(root: &Path, base: &str, opened: &str) -> Heads {
        let out = |args: &[&str]| {
            let o = Command::new("git")
                .args(args)
                .current_dir(root)
                .output()
                .unwrap();
            (
                o.status.success(),
                String::from_utf8_lossy(&o.stdout).trim().to_owned(),
            )
        };
        let head = out(&["rev-parse", "HEAD"]).1;
        let ahead = out(&["merge-base", "--is-ancestor", opened, &head])
            .0
            .then(|| {
                out(&["rev-list", "--count", &format!("{opened}..{head}")])
                    .1
                    .parse()
                    .unwrap()
            });
        let (found, mb) = out(&["merge-base", base, "HEAD"]);
        Heads {
            head,
            ahead,
            merge_base: found.then_some(mb),
        }
    }

    fn same(root: &Path, base: &str, opened: &str) {
        let by_git = heads_by_git(root, base, opened);
        assert_eq!(
            heads(root, base, opened).as_ref(),
            Some(&by_git),
            "{base} {opened}"
        );
    }

    fn rev(d: &Path, spec: &str) -> String {
        let o = Command::new("git")
            .args(["rev-parse", spec])
            .current_dir(d)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    #[test]
    fn gix_reads_heads_as_git_does() {
        let dir = repo();
        let d = dir.path();
        let first = rev(d, "HEAD");
        git(d, &["checkout", "-qb", "topic"]);
        for n in 1..=3 {
            std::fs::write(d.join("a.rs"), format!("fn a() {{ {n} }}\n")).unwrap();
            git(d, &["commit", "-qam", &format!("c{n}")]);
        }
        let third = rev(d, "HEAD");
        let second = rev(d, "HEAD~1");
        git(d, &["checkout", "-q", "main"]);
        std::fs::write(d.join("b.rs"), "fn b() {}\n").unwrap();
        git(d, &["add", "b.rs"]);
        git(d, &["commit", "-qm", "main moves"]);
        git(d, &["checkout", "-q", "topic"]);
        let cases = |d: &Path| {
            // Moved on, unchanged, rewritten (not an ancestor), unknown object, empty.
            for opened in [
                first.as_str(),
                &second,
                &third,
                "0000000000000000000000000000000000000001",
                "",
            ] {
                // A branch, a commit, a branch elsewhere, nothing.
                for base in ["main", first.as_str(), "topic~2", "no-such-branch"] {
                    same(d, base, opened);
                }
            }
        };
        cases(d);
        // Packed refs.
        git(d, &["pack-refs", "--all"]);
        assert!(!d.join(".git/refs/heads/main").exists());
        cases(d);
        // A detached HEAD.
        git(d, &["checkout", "-q", "--detach", "HEAD~1"]);
        cases(d);
        // A linked worktree, with its own HEAD.
        let wt = tempfile::tempdir().unwrap();
        let w = wt.path().join("w");
        git(
            d,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "elsewhere",
                w.to_str().unwrap(),
                &third,
            ],
        );
        std::fs::write(w.join("c.rs"), "fn c() {}\n").unwrap();
        git(&w, &["add", "c.rs"]);
        git(&w, &["commit", "-qm", "in the worktree"]);
        cases(&w);
        // An amended commit there: what the review opened on is no ancestor any more.
        let before = rev(&w, "HEAD");
        git(&w, &["commit", "-q", "--amend", "-m", "amended"]);
        same(&w, "main", &before);
        assert_eq!(heads(&w, "main", &before).unwrap().ahead, None);
    }

    #[tokio::test]
    async fn a_change_is_new_commits_a_rewrite_or_files() {
        let dir = repo();
        let d = dir.path();
        let head = nit_repo::git::out(d, ["rev-parse", "HEAD"]).await;
        let rev = || async {
            nit_repo::assemble::review_patch(d, &head, false)
                .await
                .rev()
                .to_owned()
        };
        let served = rev().await;
        let now = |rev: String| {
            let (head, served) = (head.clone(), served.clone());
            async move { local_change(d, &head, &head, &head, Some(&served), &rev).await }
        };
        assert!(!now(served.clone()).await.any(), "nothing yet");
        // An edit in the working tree.
        std::fs::write(d.join("a.rs"), "fn a() { 1 }\n").unwrap();
        assert_eq!(
            now(rev().await).await,
            nit_app::types::CodeChange {
                files: true,
                ..Default::default()
            }
        );
        // A commit.
        git(d, &["commit", "-qam", "one"]);
        assert_eq!(now(String::new()).await.commits, 1);
        // Rewritten: a review opened on that commit, which is then amended away.
        let one = nit_repo::git::out(d, ["rev-parse", "HEAD"]).await;
        std::fs::write(d.join("a.rs"), "fn a() { 2 }\n").unwrap();
        git(d, &["commit", "-qa", "--amend", "-m", "one, amended"]);
        let rewritten = local_change(d, &head, &one, &head, Some(&served), "").await;
        assert!(
            rewritten.force_pushed && rewritten.commits == 0,
            "{rewritten:?}"
        );
    }

    #[tokio::test]
    async fn only_a_change_nit_did_not_make_marks_the_review_out_of_date() {
        let dir = repo();
        let d = dir.path();
        let head = nit_repo::git::out(d, ["rev-parse", "HEAD"]).await;
        let read = || async {
            nit_repo::assemble::review_patch(d, &head, false)
                .await
                .rev()
                .to_owned()
        };
        let files = |served: Option<String>| {
            let head = head.clone();
            async move {
                let now = nit_repo::assemble::review_patch(d, &head, false)
                    .await
                    .rev()
                    .to_owned();
                local_change(d, &head, &head, &head, served.as_deref(), &now)
                    .await
                    .files
            }
        };
        let mut page = Page::default();
        page.loaded(read().await);
        // nit writes the file (a resolve, a suggestion, a pass) and the page doesn't reload.
        let before = read().await;
        std::fs::write(d.join("a.rs"), "fn a() { 1 }\n").unwrap();
        page.nit_wrote(&before, &read().await);
        assert!(!files(page.has.clone()).await, "nit's own write");
        // Then you edit it.
        std::fs::write(d.join("a.rs"), "fn a() { 2 }\n").unwrap();
        assert!(files(page.has.clone()).await, "your edit");
        // Already behind: nit's next write doesn't hide your edit.
        let before = read().await;
        std::fs::write(d.join("b.rs"), "fn b() {}\n").unwrap();
        page.nit_wrote(&before, &read().await);
        assert!(files(page.has).await, "your edit, under nit's");
    }

    #[test]
    fn a_change_is_told_once_and_again_to_a_page_that_loaded_since() {
        let edited = || CodeChange {
            files: true,
            ..Default::default()
        };
        let mut page = Page::default();
        page.loaded("one".into());
        assert!(matches!(page.tell(edited(), 1, Some("one")), Ok(Some(_))));
        assert!(matches!(page.tell(edited(), 2, Some("one")), Ok(None)));
        assert!(page.told.is_some(), "kept for a page that connects later");

        // The page loads while a look at what it had before is under way: that look says nothing,
        // and the next edit is news.
        page.loaded("two".into());
        assert!(matches!(page.tell(edited(), 3, Some("one")), Err(Outdated)));
        assert!(page.told.is_none());
        assert!(matches!(page.tell(edited(), 4, Some("two")), Ok(Some(_))));
    }
}
