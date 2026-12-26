//! Keeping an open review honest about what changed underneath it, without wasting anything:
//! the pull request is polled only while a page of the review is visible, and the working tree
//! is watched through the OS's file events (`watch::local`, below).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use crate::server::{AppState, Shared};
use nit_app::prefs;
use nit_app::sync::lock;
use nit_app::types::LiveEvent;

/// The longest nit waits between looks after errors.
const MOST: Duration = Duration::from_secs(300);

/// Whether nit looks at a pull request whose pages are all hidden, to notify you of what changes:
/// its notifications are on.
fn notifies() -> bool {
    let settings = nit_app::conf::ConfigFile::shared()
        .get()
        .config
        .notifications
        .clone();
    crate::daemon::notify::allowed(&settings, crate::daemon::notify::Kind::PullRequest)
}

/// While every page of a review is hidden, nit looks at its pull request no more often than this,
/// for notifications alone.
const HIDDEN: Duration = Duration::from_mins(2);

/// Whether the pull request is polled: a page of the review is visible, or one is open and its
/// notifications are on (then slowly, `HIDDEN`).
fn polled(s: &AppState) -> bool {
    s.visible.load(Ordering::SeqCst) > 0 || (s.sockets.load(Ordering::SeqCst) > 0 && notifies())
}

/// A page of this review became visible or hidden, connected or gone: the pull request is polled
/// while one is visible, or while one is open for its notifications, by one poller however many
/// tabs are open.
pub fn on_visibility(s: &Shared) {
    let visible = s.visible.load(Ordering::SeqCst) > 0;
    if visible {
        // A review hidden when its tree changed is checked now.
        s.nudge.notify_one();
        // You may have marked files on GitHub meanwhile.
        crate::server::marks::sync(s, true);
    }
    let mut poller = lock(&s.poller);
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
            lock(&s.poller).take();
            return;
        }
        let hidden = s.visible.load(Ordering::SeqCst) == 0;
        let every = prefs::now().poll_seconds;
        if every == 0 {
            drop(s);
            // Off: look again later in case it is turned on.
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        }
        // What the last poller saw is the review's, not this poller's: a push made while no
        // page was visible is a change from that, and is said when one is seen again.
        let tick = {
            let mut seen = s.remote.lock().await;
            s.github.watch(&mut seen).await
        };
        let code_moved = tick.code.is_some();
        if let Some(change) = tick.code.filter(|_| s.pr_review.load(Ordering::SeqCst)) {
            s.publish(&LiveEvent::Stale { change, seen: None });
        }
        if tick.refresh || code_moved {
            let github = s.github.refreshed().await;
            crate::server::marks::sync(&s, true);
            notify_changes(&s, &github);
            if tick.refresh {
                s.publish(&LiveEvent::Github { github });
            }
        } else if lock(&s.notified).is_none() {
            // The first look: what the next is compared with.
            *lock(&s.notified) = Some(s.github.state(false).await);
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

/// Notifies you of what changed on the pull request since the last look (`notify::pr_notes`):
/// checks that went red, others' comments, a push. The first look only sets what the next is
/// compared with: nothing from before nit looked is news.
fn notify_changes(s: &AppState, now: &serde_json::Value) {
    let before = lock(&s.notified).replace(now.clone());
    let Some(before) = before else { return };
    let label = now["pr"]["title"].as_str().unwrap_or_default();
    let review = crate::daemon::notify::Review { id: &s.id, label };
    for note in crate::daemon::notify::pr_notes(&before, now, review) {
        crate::daemon::notify(&note);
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

/// How the code under review stands against what the page last loaded: new commits or a rewrite
/// on HEAD since the review opened, a base whose merge base moved (a fetch), or a working tree
/// whose patch isn't the one the page has.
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

/// A patch's fingerprint, to tell whether the page has this one. Kept in memory only, never
/// stored, so it needn't be a cryptographic hash: SHA-256 took 0.15 s for a 100,000-file patch
/// (88 MB), and this takes a few milliseconds.
#[must_use]
pub fn patch_hash(patch: &str) -> String {
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(patch.as_bytes()))
}

/// nit changed the tree itself, from the patch `before` to `after` (fingerprints): when the page
/// had `before`, it is taken to have `after`. A page already behind stays behind.
pub(crate) fn seen_own_write(served: &mut Option<String>, before: &str, after: &str) {
    if served.as_deref() == Some(before) {
        *served = Some(after.to_owned());
    }
}

/// Looks at the working tree now, for a visible review: tells the pages when the code changed,
/// once per change, unless nit is the one changing it (an AI pass, an applied suggestion).
/// Says whether it looked: while nit is the one changing it, it doesn't, and must look later.
async fn check_local(s: &AppState) -> bool {
    if s.agent.busy() || lock(&s.own_write).is_some_and(|at| at.elapsed() < OWN_WRITES) {
        return false;
    }
    let opened = lock(&s.opened_head).clone();
    let seen = s.changes_seen();
    // Read now, not the kept one: the change may be a moment old.
    let now = s.files_now().await.rev().to_owned();
    // An AI pass is over: what it left is nit's own change.
    // An edit of yours made during the pass is taken as the pass's; tell them apart by
    // the pass's own files if that matters.
    if let Some(before) = lock(&s.pass_from).take() {
        seen_own_write(&mut lock(&s.served), &before, &now);
    }
    let served = lock(&s.served).clone();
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
    let yours = lock(&s.told).as_ref().is_some_and(|t| t.agent.is_empty());
    if !yours {
        change.agent = s.desk_files().await;
    }
    let mut told = lock(&s.told);
    if told.as_ref() == Some(&change) {
        return true;
    }
    *told = Some(change.clone());
    drop(told);
    s.publish(&LiveEvent::Stale {
        change,
        seen: Some(seen),
    });
    true
}

/// Watches the review's working tree and git refs through the OS's file events (`FSEvents`,
/// `inotify`) for as long as the review is open. Events are filtered, debounced, and confirmed
/// against git before a page hears of them; a hidden review is checked when it is next visible.
/// Without file events (the watch limit hit on a huge repository, or a watch that won't start) it
/// checks on a slow timer while visible instead.
pub fn watch_local(s: &Shared) {
    let review = Arc::downgrade(s);
    let root = s.root.clone();
    let tree = Arc::clone(&s.tree);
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
        let mut pending = review.upgrade().is_some_and(|s| lock(&s.served).is_some());
        let mut slow = tokio::time::interval(if watcher.is_some() {
            Duration::from_secs(60)
        } else {
            FALLBACK
        });
        loop {
            let Some(s) = review.upgrade() else { return };
            let nudge = Arc::clone(&s.nudge);
            // A look put off while nit was changing the tree is tried again soon.
            let retry = pending && s.visible.load(Ordering::SeqCst) > 0;
            drop(s);
            tokio::select! {
                () = tokio::time::sleep(OWN_WRITES), if retry => {}
                Some(_) = rx.recv() => {
                    // Quiet for a moment first.
                    while tokio::time::timeout(QUIET, rx.recv()).await.is_ok_and(|e| e.is_some()) {}
                    pending = true;
                }
                () = nudge.notified() => {}
                _ = slow.tick() => {
                    // Without events, the timer is the event; with them, it only notices the
                    // review has gone.
                    if watcher.is_none() {
                        tree.changed();
                        pending = true;
                    }
                }
            }
            let Some(s) = review.upgrade() else { return };
            if operation.swap(false, Ordering::SeqCst) {
                s.publish(&LiveEvent::Conflicts);
            }
            if pending && s.visible.load(Ordering::SeqCst) > 0 {
                pending = !check_local(&s).await;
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
            nit_repo::git::review_patch(d, &head, false)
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
            nit_repo::git::review_patch(d, &head, false)
                .await
                .rev()
                .to_owned()
        };
        let files = |served: Option<String>| {
            let head = head.clone();
            async move {
                let now = nit_repo::git::review_patch(d, &head, false)
                    .await
                    .rev()
                    .to_owned();
                local_change(d, &head, &head, &head, served.as_deref(), &now)
                    .await
                    .files
            }
        };
        let mut served = Some(read().await);
        // nit writes the file (a resolve, a suggestion, a pass) and the page doesn't reload.
        let before = read().await;
        std::fs::write(d.join("a.rs"), "fn a() { 1 }\n").unwrap();
        seen_own_write(&mut served, &before, &read().await);
        assert!(!files(served.clone()).await, "nit's own write");
        // Then you edit it.
        std::fs::write(d.join("a.rs"), "fn a() { 2 }\n").unwrap();
        assert!(files(served.clone()).await, "your edit");
        // Already behind: nit's next write doesn't hide your edit.
        let before = read().await;
        std::fs::write(d.join("b.rs"), "fn b() {}\n").unwrap();
        seen_own_write(&mut served, &before, &read().await);
        assert!(files(served).await, "your edit, under nit's");
    }
}
