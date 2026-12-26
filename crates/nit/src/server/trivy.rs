//! Trivy, built into nit: each review is scanned in its own worktree, so Trivy reads the
//! repository's `trivy.yaml` and `.trivyignore`, and what it finds goes to the page as a `trivy`
//! live event. A scan is kept by its patch and settings: loading the same review again shows it at
//! once, and a scan for an older patch is stopped, its process group with it.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Instant;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

use super::api::{ok, ApiResult};
use super::state::{AppState, Shared};
use nit_app::conf::{ConfigFile, Trivy, TrivyScanner, TrivySeverity};
use nit_app::types::{now_ms, LiveEvent, TrivyFinding, TrivyLevel, TrivyScan, TrivyState};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/trivy", get(now))
        .route("/api/trivy/scan", post(scan_now))
}

/// The scans kept: a review switched back to an earlier patch shows its scan without running
/// Trivy again.
const KEPT: usize = 8;

/// The review's scan: the latest, the ones kept, and the one running; `changed` wakes whoever
/// waits for a scan to settle.
pub struct Scans(Mutex<Inner>, tokio::sync::Notify);

struct Inner {
    now: Option<TrivyScan>,
    kept: VecDeque<TrivyScan>,
    running: Option<tokio::task::AbortHandle>,
    /// The last `seq` given out.
    seq: u64,
}

impl Default for Scans {
    fn default() -> Self {
        Self(
            Mutex::new(Inner {
                now: None,
                kept: VecDeque::new(),
                running: None,
                seq: u64::try_from(now_ms()).unwrap_or(0),
            }),
            tokio::sync::Notify::new(),
        )
    }
}

impl Drop for Scans {
    /// The review closed: its scan stops, and the process group with it.
    fn drop(&mut self) {
        if let Some(task) = self.lock().running.take() {
            task.abort();
        }
    }
}

impl Scans {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn now(&self) -> Option<TrivyScan> {
        self.lock().now.clone()
    }

    /// Makes `scan` the review's and tells the page.
    fn show(&self, s: &AppState, scan: TrivyScan) {
        let scan = self.set(scan);
        s.publish(&LiveEvent::Trivy { scan });
    }

    /// Makes `scan` the review's, keeps it when done, and wakes whoever waits for it.
    fn set(&self, mut scan: TrivyScan) -> TrivyScan {
        let mut inner = self.lock();
        inner.seq += 1;
        scan.seq = inner.seq;
        if scan.state == TrivyState::Done {
            inner.kept.retain(|k| k.key != scan.key);
            inner.kept.push_front(scan.clone());
            inner.kept.truncate(KEPT);
        }
        inner.now = Some(scan.clone());
        drop(inner);
        self.1.notify_waiters();
        scan
    }

    /// The scan `key` names once it has settled; still running after `most`, as it is then.
    async fn settled(&self, key: &str, most: std::time::Duration) -> Option<TrivyScan> {
        let wait = async {
            loop {
                let changed = self.1.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if let Some(now) = self
                    .now()
                    .filter(|n| n.key == key && n.state != TrivyState::Running)
                {
                    return now;
                }
                changed.await;
            }
        };
        match tokio::time::timeout(most, wait).await {
            Ok(scan) => Some(scan),
            Err(_) => self.now().filter(|n| n.key == key),
        }
    }
}

/// How long a co-review waits for Trivy before going on without it: a scan takes about a second,
/// a first one that fetches Trivy's database much longer.
const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The scan of the review's patch as it stands, started if none is kept or running, once it has
/// settled; still running after [`WAIT`], as it is then.
pub async fn settled(s: &Shared) -> Option<TrivyScan> {
    let patch = s.patch(false).await;
    let key = start(s, &patch, false, false).await;
    s.trivy.settled(&key, WAIT).await
}

/// What the settings make of Trivy's command line.
struct Settings {
    on: bool,
    run: Vec<String>,
    lowest: TrivyLevel,
    everything: bool,
    /// Trivy needs its vulnerability database to scan dependencies: a large first download, which
    /// you're asked about first. Its other downloads are small, and aren't.
    needs_database: bool,
}

fn settings() -> Settings {
    settings_of(&ConfigFile::shared().get().config.trivy)
}

fn settings_of(t: &Trivy) -> Settings {
    let lowest = match t.severity {
        TrivySeverity::Critical => TrivyLevel::Critical,
        TrivySeverity::High => TrivyLevel::High,
        TrivySeverity::Medium => TrivyLevel::Medium,
        TrivySeverity::Low => TrivyLevel::Low,
    };
    let scanners: Vec<&str> = t
        .scanners
        .iter()
        .map(|s| match s {
            TrivyScanner::Vuln => "vuln",
            TrivyScanner::Secret => "secret",
            TrivyScanner::Misconfig => "misconfig",
            TrivyScanner::License => "license",
        })
        .collect();
    let severities: Vec<&str> = LEVELS
        .iter()
        .filter(|(l, _)| *l <= lowest)
        .map(|(_, name)| *name)
        .collect();
    let mut run: Vec<String> = ["trivy", "fs", "--format", "sarif", "--quiet"]
        .map(String::from)
        .into();
    run.extend([
        "--scanners".into(),
        scanners.join(","),
        "--severity".into(),
        severities.join(","),
        ".".into(),
    ]);
    Settings {
        on: t.on && !scanners.is_empty(),
        run,
        lowest,
        everything: t.everything,
        needs_database: t.scanners.contains(&TrivyScanner::Vuln),
    }
}

const LEVELS: [(TrivyLevel, &str); 4] = [
    (TrivyLevel::Critical, "CRITICAL"),
    (TrivyLevel::High, "HIGH"),
    (TrivyLevel::Medium, "MEDIUM"),
    (TrivyLevel::Low, "LOW"),
];

/// Scans the review's patch as it stands, unless its scan is kept or running; `again` scans even
/// so. Settles in the background: the page hears of it on the live connection.
pub fn scan(s: &Shared, again: bool) {
    let page = Arc::downgrade(s);
    tokio::spawn(async move {
        let Some(s) = page.upgrade() else { return };
        let patch = s.patch(false).await;
        start(&s, &patch, again, false).await;
    });
}

/// Starts the scan `patch` needs, and gives its key. Before Trivy has its database it waits for
/// `download`: you're asked before that first download.
async fn start(s: &Shared, patch: &str, again: bool, download: bool) -> String {
    let set = settings();
    let key = format!(
        "{}·{}·{:?}·{}",
        crate::watch::patch_hash(patch),
        set.run.join(" "),
        set.lowest,
        set.everything
    );
    let scan = |state| TrivyScan {
        seq: 0,
        state,
        key: key.clone(),
        started_at: now_ms(),
        took_ms: None,
        findings: vec![],
        outside: 0,
        error: None,
    };
    let scans = &s.trivy;
    if !set.on || !installed("trivy") {
        if let Some(task) = scans.lock().running.take() {
            task.abort();
        }
        let state = if set.on {
            TrivyState::Missing
        } else {
            TrivyState::Off
        };
        scans.show(s, scan(state));
        return key;
    }
    {
        let inner = scans.lock();
        let current = inner.now.as_ref().filter(|n| n.key == key);
        if !again && current.is_some_and(|n| n.state == TrivyState::Running) {
            return key;
        }
        let kept = inner.kept.iter().find(|k| k.key == key).cloned();
        drop(inner);
        if let Some(kept) = kept.filter(|_| !again) {
            scans.show(s, kept);
            return key;
        }
    }
    if set.needs_database && !download && !has_database(&s.root).await {
        scans.show(s, scan(TrivyState::NeedsDatabase));
        return key;
    }
    let running = scan(TrivyState::Running);
    let changed: BTreeSet<String> = nit_ai::guidelines::changed_paths(patch)
        .into_iter()
        .collect();
    let (page, root) = (Arc::downgrade(s), s.root.clone());
    let mut inner = scans.lock();
    if let Some(old) = inner.running.take() {
        old.abort();
    }
    let task = tokio::spawn(finish(page, root, set, changed, running.clone()));
    inner.running = Some(task.abort_handle());
    drop(inner);
    scans.show(s, running);
    key
}

async fn finish(
    page: Weak<AppState>,
    root: std::path::PathBuf,
    set: Settings,
    changed: BTreeSet<String>,
    mut scan: TrivyScan,
) {
    let started = Instant::now();
    let read = run(&root, &set.run)
        .await
        .and_then(|out| read_sarif(&out, &changed, set.everything, set.lowest));
    scan.took_ms = Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX));
    match read {
        Ok((findings, outside)) => {
            scan.state = TrivyState::Done;
            scan.findings = findings;
            scan.outside = outside;
        }
        Err(e) => {
            scan.state = TrivyState::Failed;
            scan.error = Some(e);
        }
    }
    let Some(s) = page.upgrade() else { return };
    s.trivy.lock().running = None;
    s.trivy.show(&s, scan);
}

/// The worktrees whose Trivy is known to have its database: it's asked only until it has. By
/// worktree, as a repository's `trivy.yaml` can give Trivy its own cache folder.
static HAS_DATABASE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

/// Whether Trivy has its vulnerability database, by its own word (`trivy version`) in `root`.
async fn has_database(root: &Path) -> bool {
    if HAS_DATABASE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(root)
    {
        return true;
    }
    let asked = tokio::process::Command::new("trivy")
        .args(["version", "--format", "json"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let said = match tokio::time::timeout(std::time::Duration::from_secs(15), asked).await {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    };
    let has = downloaded(&said);
    if has {
        HAS_DATABASE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(root.to_path_buf());
    }
    has
}

/// Whether `trivy version --format json` names a vulnerability database. An answer nit can't read
/// counts as yes: Trivy then scans, and says itself what's wrong.
pub(crate) fn downloaded(version: &str) -> bool {
    serde_json::from_str::<Value>(version.trim()).map_or(true, |said| {
        said.get("VulnerabilityDB").is_some_and(|db| !db.is_null())
    })
}

fn installed(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join(program).is_file()))
}

/// Stops the process group it is given when dropped: a scan stopped for a newer patch, or for a
/// closed review, takes Trivy's own children with it.
struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(pid) = self
            .0
            .and_then(|p| rustix::process::Pid::from_raw(p.cast_signed()))
        {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
}

/// Runs `command` in `root`, in a process group of its own, and gives what it printed.
async fn run(root: &Path, command: &[String]) -> Result<String, String> {
    let mut child = tokio::process::Command::new(&command[0])
        .args(&command[1..])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("Trivy couldn't start: {e}"))?;
    let mut group = Group(child.id());
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err("Trivy couldn't start: no output".into());
    };
    let (mut out, mut err) = (String::new(), String::new());
    let _ = tokio::join!(
        stdout.read_to_string(&mut out),
        stderr.read_to_string(&mut err)
    );
    let status = child.wait().await.map_err(|e| e.to_string())?;
    // Ended by itself: nothing of its group is left to stop.
    group.0 = None;
    if out.trim().is_empty() {
        let said = err
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("it printed nothing");
        return Err(match status.code() {
            Some(code) => format!("Trivy stopped with code {code}: {said}"),
            None => format!("Trivy was stopped: {said}"),
        });
    }
    Ok(out)
}

/// Trivy's SARIF as findings, worst first: those in `changed` files (any file with `everything`),
/// and how many more are in other files. Findings below `lowest` are left out.
pub(crate) fn read_sarif(
    text: &str,
    changed: &BTreeSet<String>,
    everything: bool,
    lowest: TrivyLevel,
) -> Result<(Vec<TrivyFinding>, usize), String> {
    let doc: Value =
        serde_json::from_str(text).map_err(|e| format!("Trivy's answer isn't SARIF: {e}"))?;
    let none = vec![];
    let mut found = vec![];
    let mut outside = 0;
    for run in doc["runs"].as_array().unwrap_or(&none) {
        let rules = run["tool"]["driver"]["rules"].as_array().unwrap_or(&none);
        for res in run["results"].as_array().unwrap_or(&none) {
            let id = res["ruleId"].as_str().unwrap_or_default();
            let rule = res["ruleIndex"]
                .as_u64()
                .and_then(|i| rules.get(usize::try_from(i).ok()?))
                .or_else(|| rules.iter().find(|r| r["id"] == id));
            let Some(severity) = level(res, rule) else {
                continue;
            };
            if severity > lowest {
                continue;
            }
            let at = &res["locations"][0]["physicalLocation"];
            let path = at["artifactLocation"]["uri"].as_str().unwrap_or_default();
            let path = path.trim_start_matches("file://").trim_start_matches("./");
            if !everything && !changed.contains(path) {
                outside += 1;
                continue;
            }
            let line = at["region"]["startLine"]
                .as_u64()
                .and_then(|l| u32::try_from(l).ok())
                .unwrap_or(1)
                .max(1);
            let end = at["region"]["endLine"]
                .as_u64()
                .and_then(|l| u32::try_from(l).ok())
                .unwrap_or(line)
                .max(line);
            let title = rule
                .and_then(|r| r["shortDescription"]["text"].as_str())
                .or_else(|| res["message"]["text"].as_str())
                .unwrap_or(id);
            found.push(TrivyFinding {
                path: path.to_owned(),
                line,
                end,
                severity,
                rule: id.to_owned(),
                title: title.lines().next().unwrap_or(id).trim().to_owned(),
                url: rule
                    .and_then(|r| r["helpUri"].as_str())
                    .filter(|u| u.starts_with("https://"))
                    .map(str::to_owned),
            });
        }
    }
    found.sort_by(|a, b| {
        (a.severity, &a.path, a.line, &a.rule).cmp(&(b.severity, &b.path, b.line, &b.rule))
    });
    found.dedup();
    Ok((found, outside))
}

/// A result's severity: Trivy tags its rules with one; another scanner's level says less.
fn level(res: &Value, rule: Option<&Value>) -> Option<TrivyLevel> {
    let tags = rule.and_then(|r| r["properties"]["tags"].as_array());
    let tagged = tags.and_then(|tags| {
        LEVELS
            .iter()
            .find(|(_, name)| tags.iter().any(|t| t.as_str() == Some(name)))
            .map(|(l, _)| *l)
    });
    tagged.or_else(|| {
        let said = res["level"]
            .as_str()
            .or_else(|| rule.and_then(|r| r["defaultConfiguration"]["level"].as_str()));
        match said {
            Some("error") => Some(TrivyLevel::High),
            Some("note") => Some(TrivyLevel::Low),
            Some("none") => None,
            // SARIF's default level.
            _ => Some(TrivyLevel::Medium),
        }
    })
}

async fn now(State(s): State<Shared>) -> ApiResult {
    ok(json!({ "scan": s.trivy.now() }))
}

#[derive(Deserialize)]
struct ScanNow {
    #[serde(default)]
    again: bool,
    /// You said yes to Trivy's first download of its database.
    #[serde(default)]
    download: bool,
}

/// Scans now: `again` even when this patch's scan is kept. The scan settles on the live
/// connection.
async fn scan_now(State(s): State<Shared>, Json(body): Json<ScanNow>) -> ApiResult {
    let patch = s.patch(false).await;
    start(&s, &patch, body.again, body.download).await;
    ok(json!({ "scan": s.trivy.now() }))
}

#[cfg(test)]
mod tests;
