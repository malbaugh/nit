//! CI as an agent reads it: the pull request's checks, the errors the change introduces, and
//! the security scanners' scan.

use std::fmt::Write;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::text::{typed, Said};
use super::Engine;
use nit_app::types::{ScannerRun, ScannerState, SecurityFinding, SecurityScan};

/// CI as `checks` answers it: the pull request's checks and the lines they flag, the errors the
/// change introduces by the language servers here, and the security scanners' scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Ci {
    /// nit can read a pull request on GitHub for this branch: without one there is no CI.
    pub pull_request: bool,
    /// The checks of the pull request's head commit.
    pub checks: Vec<Check>,
    /// The lines the checks flag, without the runner's notes about itself.
    pub annotations: Vec<Annotation>,
    /// The errors the change introduces, as the language servers here see them.
    pub introduced: Option<Introduced>,
    /// The security scanners' scan of the changed files, where they scan.
    pub security: Option<SecurityScan>,
}

/// One check of the pull request's head commit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Check {
    pub name: String,
    /// "failure", "pending", "success" or "neutral".
    pub state: String,
    pub summary: Option<String>,
    pub url: Option<String>,
}

/// A line a check flags.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Annotation {
    /// The check's name.
    pub check: String,
    pub path: String,
    pub start: u64,
    pub end: u64,
    /// "failure", "warning" or "notice".
    pub level: String,
    pub title: Option<String>,
    pub message: String,
}

impl Annotation {
    /// The runner's note about itself, not about the code: a step's exit code ("Process
    /// completed with exit code 1.") and its notices (a deprecated action, a runner image).
    fn runner_noise(&self) -> bool {
        self.path == ".github"
            && (self.message.starts_with("Process completed with exit code")
                || self.level == "notice")
    }
}

/// The errors the change introduces, as the language servers here see them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct Introduced {
    /// Why the servers' errors can't be judged the change's, when they can't (the packages
    /// aren't installed here, or its imports don't resolve): then nothing else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub cant_tell: Option<String>,
    pub errors: Vec<IntroducedError>,
    /// Errors in these files on neither a changed line nor a use of a changed name: not the
    /// change's.
    pub other: u64,
    /// Files the servers said nothing on in time: not clean, unknown.
    pub unanswered: Vec<String>,
    /// How many files the servers answered for.
    pub answered: u64,
    /// Servers loading, off, or that couldn't answer.
    pub notes: Vec<String>,
}

/// An error that is the change's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct IntroducedError {
    pub path: String,
    pub line: u64,
    pub message: String,
    /// Why it is the change's: "changed", on a line the change touched; "use", at a use of
    /// `name`, which the change altered.
    pub rule: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub name: Option<String>,
}

/// How many lines of an annotation's message, after its first, a failed check shows.
const ANNOTATION_LINES: usize = 40;

/// One line of an annotation's message, trimmed and cut at 300 characters.
fn cut_line(line: &str) -> String {
    let line = line.trim();
    match line.char_indices().nth(300) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

/// `s`, or nothing for none.
fn or_empty(s: Option<&String>) -> &str {
    s.map_or("", String::as_str)
}

impl Ci {
    /// From the pull request as the page has it (`GitHubState`), the language servers' errors
    /// (null where there are none to ask), and the scan.
    pub(super) fn of(github: &Value, local: &Value, security: Option<SecurityScan>) -> Self {
        let annotations: Vec<Annotation> = typed(&github["annotations"]);
        Self {
            pull_request: github["status"] == "ready",
            checks: typed(&github["checks"]),
            annotations: annotations
                .into_iter()
                .filter(|a| !a.runner_noise())
                .collect(),
            introduced: (!local.is_null()).then(|| typed(local)),
            security,
        }
    }

    /// CI's checks and the errors the change introduces; with neither, a line saying so. Then
    /// the scan.
    pub(super) fn said(&self) -> Said {
        let local = self.introduced_text();
        let ci = self.checks_text();
        let ci = if local.is_empty() && !self.pull_request {
            ci + " Nothing more here."
        } else {
            ci + &local
        };
        Said::new(self, ci + &security_section(self.security.as_ref()))
    }

    /// The errors the change introduces, by the language servers: after CI, and only where CI's
    /// own typecheck can't say (none ran, it's still running, or there is no pull request).
    pub(super) fn introduced_text(&self) -> String {
        let Some(local) = &self.introduced else {
            return String::new();
        };
        let typecheck = self.checks.iter().find(|c| {
            let name = c.name.to_lowercase();
            ["typecheck", "type check", "tsc", "types"]
                .iter()
                .any(|t| name.contains(t))
        });
        let mut out = String::from("\n== Errors the change introduces (language servers, here)\n");
        if let Some(check) = typecheck.filter(|c| c.state != "pending") {
            let _ = writeln!(
                out,
                "CI's {} ran on the head commit: its result above is the change's.",
                check.name
            );
            return out;
        }
        if let Some(why) = &local.cant_tell {
            let _ = writeln!(out, "Not answered: {why}");
            for note in &local.notes {
                let _ = writeln!(out, "{note}");
            }
            return out;
        }
        for e in &local.errors {
            let rule = match (e.rule.as_str(), &e.name) {
                ("use", Some(name)) => format!("at a use of {name}, which the change altered"),
                _ => "on a line the change touched".to_owned(),
            };
            let _ = writeln!(
                out,
                "{}:{}  [{rule}] {}",
                e.path,
                e.line,
                e.message.lines().next().unwrap_or_default()
            );
        }
        if local.errors.is_empty() && local.answered > 0 {
            out.push_str(
                "None on the lines the change touched or at the uses of what it changed.\n",
            );
        }
        if local.other > 0 {
            let (errors, are) = if local.other == 1 {
                ("error", "isn't")
            } else {
                ("errors", "aren't")
            };
            let _ = writeln!(
                out,
                "({} other {errors} in these files {are} on a changed line or a use of a changed name: nit doesn't count them as the change's.)",
                local.other
            );
        }
        if !local.unanswered.is_empty() {
            let _ = writeln!(
                out,
                "The server said nothing in time on: {}.",
                local.unanswered.join(", ")
            );
        }
        for note in &local.notes {
            let _ = writeln!(out, "{note}");
        }
        out
    }

    /// The pull request's checks as an agent reads them: failures with the lines they flag and
    /// how to read their logs, then what runs and how many passed.
    pub(super) fn checks_text(&self) -> String {
        if !self.pull_request {
            return "No pull request on GitHub that nit can read for this branch (or nit isn't signed in to GitHub), so no CI.".to_owned();
        }
        if self.checks.is_empty() {
            return "The pull request's head commit has no checks.".to_owned();
        }
        let of = |state: &'static str| self.checks.iter().filter(move |c| c.state == state);
        let mut out = format!(
            "{} failed, {} running, {} passed, {} other.\n",
            of("failure").count(),
            of("pending").count(),
            of("success").count(),
            of("neutral").count()
        );
        for c in of("failure") {
            let summary = or_empty(c.summary.as_ref());
            let _ = writeln!(
                out,
                "\nFailed: {}{}",
                c.name,
                if summary.is_empty() {
                    String::new()
                } else {
                    format!(": {summary}")
                }
            );
            for a in self.annotations.iter().filter(|a| a.check == c.name) {
                let title = or_empty(a.title.as_ref());
                // The whole message: a test's assertion names what failed on the lines after its
                // first, which is what the agent came for.
                let mut lines = a.message.lines().filter(|l| !l.trim().is_empty());
                let _ = writeln!(
                    out,
                    "  {}:{} [{}] {}{}",
                    a.path,
                    a.start,
                    a.level,
                    if title.is_empty() {
                        String::new()
                    } else {
                        format!("{title}: ")
                    },
                    lines.next().unwrap_or("")
                );
                let rest: Vec<&str> = lines.collect();
                for line in rest.iter().take(ANNOTATION_LINES) {
                    let _ = writeln!(out, "      {}", cut_line(line));
                }
                if rest.len() > ANNOTATION_LINES {
                    let _ = writeln!(
                        out,
                        "      ({} more lines: read the log below)",
                        rest.len() - ANNOTATION_LINES
                    );
                }
            }
            let url = or_empty(c.url.as_ref());
            let job = url
                .rsplit_once("/job/")
                .and_then(|(_, j)| j.split(['/', '?']).next())
                .filter(|j| j.chars().all(|c| c.is_ascii_digit()) && !j.is_empty());
            match job {
                Some(job) => {
                    let _ = writeln!(out, "  log: gh run view --log-failed --job {job}");
                }
                None if !url.is_empty() => {
                    let _ = writeln!(out, "  details: {url}");
                }
                None => {}
            }
        }
        let running: Vec<&str> = of("pending").map(|c| c.name.as_str()).collect();
        if !running.is_empty() {
            let _ = writeln!(out, "\nRunning: {}", running.join(", "));
        }
        out
    }
}

/// CI's checks, the errors the change introduces, and the scan.
pub(super) async fn checks_and_errors(engine: &Arc<dyn Engine>) -> Said {
    let (github, local, security) = tokio::join!(
        engine.github(),
        engine.introduced(),
        Arc::clone(engine).security()
    );
    Ci::of(&github, &local, security).said()
}

/// How many of the scanners' findings the first answer lists; `checks` lists them all.
const MOST_FINDINGS: usize = 15;

/// The scanners' findings as the reviewer's first answer has them: one item, since a scanner
/// can't tell whether the code reaches what it found and the reviewer can.
pub(super) fn security_item(scan: Option<&SecurityScan>) -> Option<String> {
    let scan = scan?;
    if scan.findings.is_empty() {
        return None;
    }
    let n = scan.findings.len();
    let more = n.saturating_sub(MOST_FINDINGS);
    let mut lines = finding_lines(scan, &scan.findings[..n.min(MOST_FINDINGS)]);
    if more > 0 {
        let _ = write!(lines, "\n   and {more} more: checks lists them all.");
    }
    Some(format!(
        "The security scanners found {n} in the changed files. A scanner can't tell whether this code reaches what it found, so decide each: is the vulnerable call made, with input someone else controls; is the secret real, and does anything read it; does the misconfiguration apply where this runs? One that matters is a finding on the changed line that brings it in or makes it reachable, with its rule in the body. One that doesn't is cleared, with its rule in the concern and why it doesn't apply.\n   {lines}"
    ))
}

/// The scan as `checks` answers it: each scanner's state, then every finding.
fn security_section(scan: Option<&SecurityScan>) -> String {
    let Some(scan) = scan else {
        return String::new();
    };
    let states: Vec<String> = scan.scanners.iter().map(scanner_said).collect();
    let found = if scan.findings.is_empty() {
        "Nothing found in the changed files.".to_owned()
    } else {
        format!(
            "{} found in the changed files:\n   {}",
            scan.findings.len(),
            finding_lines(scan, &scan.findings)
        )
    };
    let outside = if scan.outside > 0 {
        format!(" {} more in files the change leaves alone.", scan.outside)
    } else {
        String::new()
    };
    format!(
        "\n\n== Security scanners\n{}\n{found}{outside}",
        states.join("\n")
    )
}

/// One scanner's state in a line.
fn scanner_said(run: &ScannerRun) -> String {
    let name = &run.name;
    let why = run.error.as_deref().unwrap_or("it gave no reason");
    match run.state {
        ScannerState::Off => format!("{name} is off in nit's settings."),
        ScannerState::Missing => format!("{name} isn't installed."),
        ScannerState::NeedsDatabase => format!("{name} hasn't downloaded its database yet, and nit asks the person before it does, so it didn't scan."),
        ScannerState::Running => format!("{name} is still scanning."),
        ScannerState::Done => format!("{name} found {}.", run.found),
        ScannerState::Failed => format!("{name} failed: {why}"),
        ScannerState::NoAccess | ScannerState::Disabled => format!("{name} can't be read: {why}"),
    }
}

/// One line a finding: severity, scanner, rule, title and place.
fn finding_lines(scan: &SecurityScan, findings: &[SecurityFinding]) -> String {
    let name = |id: &str| {
        scan.scanners
            .iter()
            .find(|s| s.id == id)
            .map_or_else(|| id.to_owned(), |s| s.name.clone())
    };
    findings
        .iter()
        .map(|f| {
            format!(
                "{} {} ({}): {} ({}:{})",
                f.severity.name(),
                f.rule,
                name(&f.scanner),
                f.title,
                f.path,
                f.line
            )
        })
        .collect::<Vec<_>>()
        .join("\n   ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::canned::Canned;
    use serde_json::json;

    fn checks(github: &Value) -> String {
        Ci::of(github, &Value::Null, None).checks_text()
    }

    /// The errors the change introduces come after CI's results: not at all when CI's own
    /// typecheck ran, a setup it can't judge said as such, and "none" only when a file was read.
    #[test]
    fn the_changes_errors_follow_ci_and_never_claim_more_than_was_read() {
        let introduced =
            |github: &Value, local: &Value| Ci::of(github, local, None).introduced_text();
        let pr = json!({"status": "ready", "checks": [{"name": "Typecheck", "state": "success"}]});
        let found = json!({"errors": [{"path": "src/use.ts", "line": 2, "rule": "use", "name": "total", "message": "Expected 2 arguments, but got 1."}], "other": 1, "answered": 2, "unanswered": [], "notes": []});
        assert!(introduced(&pr, &found).contains("CI's Typecheck ran on the head commit"));
        let local = introduced(&json!({"status": "none"}), &found);
        assert!(
            local.contains(
                "src/use.ts:2  [at a use of total, which the change altered] Expected 2 arguments"
            ),
            "{local}"
        );
        assert!(
            local.contains("(1 other error in these files isn't"),
            "{local}"
        );
        let cant = introduced(
            &json!({}),
            &json!({"cantTell": "can't tell which errors are the change's: x"}),
        );
        assert!(cant.contains("Not answered: can't tell"), "{cant}");
        let unread = introduced(
            &json!({}),
            &json!({"errors": [], "answered": 0, "unanswered": ["a.ts"], "notes": []}),
        );
        assert!(!unread.contains("None on"), "{unread}");
        assert!(unread.contains("said nothing in time on: a.ts"), "{unread}");
        assert_eq!(introduced(&json!({}), &Value::Null), "");
    }

    #[test]
    fn checks_lead_with_failures_and_the_lines_they_flag() {
        let github = futures_util::FutureExt::now_or_never(Canned.github()).unwrap();
        let ci = Ci::of(&github, &Value::Null, None);
        assert_eq!(
            ci.checks_text(),
            "1 failed, 1 running, 1 passed, 0 other.\n\nFailed: Lint: 2 errors\n  src/a.ts:526 [failure] no-raw-rounding: Use round from @shop/utils\n      more\n  log: gh run view --log-failed --job 123\n\nRunning: Build\n"
        );
        let said = ci.said();
        assert_eq!(said.data["pullRequest"], true);
        assert_eq!(
            said.data["checks"][0],
            json!({"name": "Lint", "state": "failure", "summary": "2 errors", "url": "https://github.com/o/r/actions/runs/9/job/123"})
        );
        assert_eq!(said.data["annotations"][0]["start"], 526);
        assert!(said.data["introduced"].is_null() && said.data["security"].is_null());
        assert!(checks(&json!({"status": "no-pr"})).starts_with("No pull request"));
    }

    /// A test's assertion names what failed after its first line, and the runner's own lines about
    /// the step say nothing about the code.
    #[test]
    fn a_failed_checks_whole_message_shows_and_the_runners_noise_doesnt() {
        let github = json!({
            "status": "ready",
            "checks": [{"name": "test", "state": "failure", "summary": "", "url": ""}],
            "annotations": [
                {"check": "test", "path": "apps/shop/conformance.test.ts", "start": 40, "level": "failure", "title": "",
                 "message": "AssertionError: New conformance violations:\n\n  client.ts:526 Math.round\n  resize.ts:227 Math.round"},
                {"check": "test", "path": ".github", "start": 77, "level": "failure", "title": "",
                 "message": "Process completed with exit code 1."},
                {"check": "test", "path": ".github", "start": 1, "level": "notice", "title": "",
                 "message": "Node.js 20 actions are deprecated."}
            ]
        });
        let said = checks(&github);
        assert!(
            said.contains("AssertionError: New conformance violations:\n      client.ts:526 Math.round\n      resize.ts:227 Math.round\n"),
            "{said}"
        );
        assert!(
            !said.contains("exit code") && !said.contains("deprecated"),
            "{said}"
        );
        let long = (0..60)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let said = checks(&json!({"status": "ready",
            "checks": [{"name": "t", "state": "failure", "summary": "", "url": ""}],
            "annotations": [{"check": "t", "path": "a.ts", "start": 1, "level": "failure", "title": "", "message": long}]}));
        assert!(
            said.contains("line 40\n") && !said.contains("line 41\n"),
            "{said}"
        );
        assert!(
            said.contains("(19 more lines: read the log below)"),
            "{said}"
        );
    }

    fn security_scan(state: &str, findings: usize) -> Option<SecurityScan> {
        let found: Vec<Value> = (1..=findings)
            .map(|i| json!({"scanner": if i == 2 { "gitleaks" } else { "trivy" }, "path": "package-lock.json", "line": i, "end": i,
                "severity": if i == 1 { "critical" } else { "high" }, "rule": format!("CVE-{i}"), "title": format!("lodash {i}"), "url": null}))
            .collect();
        let run = |id: &str, name: &str| {
            json!({"id": id, "name": name, "source": "nit", "state": state, "tookMs": 900, "found": findings,
            "error": if state == "failed" { json!("no database") } else { Value::Null }, "fix": null, "link": null})
        };
        serde_json::from_value(json!({"seq": 1, "key": "k", "startedAt": 0, "scanners": [run("trivy", "Trivy"), run("gitleaks", "Gitleaks")],
            "findings": found, "outside": 2}))
        .ok()
    }

    #[test]
    fn the_scanners_findings_are_one_item_to_decide_listing_the_first_fifteen() {
        let item = security_item(security_scan("done", 17).as_ref()).unwrap();
        assert!(item.starts_with("The security scanners found 17 in the changed files. A scanner can't tell whether this code reaches what it found, so decide each"), "{item}");
        assert!(item.contains("\n   CRITICAL CVE-1 (Trivy): lodash 1 (package-lock.json:1)\n   HIGH CVE-2 (Gitleaks): lodash 2 (package-lock.json:2)"), "{item}");
        assert!(
            item.contains("HIGH CVE-15") && !item.contains("CVE-16"),
            "{item}"
        );
        assert!(
            item.ends_with("and 2 more: checks lists them all."),
            "{item}"
        );
        for quiet in [
            security_scan("done", 0),
            security_scan("running", 0),
            security_scan("missing", 0),
            None,
        ] {
            assert_eq!(security_item(quiet.as_ref()), None, "{quiet:?}");
        }
    }

    #[test]
    fn checks_lists_every_finding_and_each_scanners_state() {
        let all = security_section(security_scan("done", 17).as_ref());
        assert!(
            all.starts_with("\n\n== Security scanners\nTrivy found 17.\nGitleaks found 17.\n17 found in the changed files:\n   CRITICAL CVE-1 (Trivy)"),
            "{all}"
        );
        assert!(
            all.contains("CVE-17") && all.ends_with(" 2 more in files the change leaves alone."),
            "{all}"
        );
        let said = |state: &str| security_section(security_scan(state, 0).as_ref());
        assert!(said("done").contains("Nothing found in the changed files."));
        assert!(said("missing").contains("Trivy isn't installed."));
        assert!(said("off").contains("Gitleaks is off"));
        assert!(said("running").contains("Trivy is still scanning."));
        assert!(said("failed").contains("Trivy failed: no database"));
        assert!(said("no_access").contains("Trivy can't be read: it gave no reason"));
        assert_eq!(security_section(None), "");
    }
}
