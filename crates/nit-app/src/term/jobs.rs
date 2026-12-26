//! AI jobs and apply runs in the terminal's log: a line as each starts and ends, its tools on the
//! status line.

use super::{busy, c, duration, idle, log, redraw, rounded_secs, status};
use crate::text::plural;
use crate::types::{AgentRun, Job, JobKind, LiveEvent, OutcomeStatus, RunState};

fn took(from: i64, to: Option<i64>) -> String {
    let ms = to.unwrap_or(from) - from;
    c::dim(&duration(rounded_secs(ms)))
}

fn failed(what: &str, error: Option<&str>) {
    log(
        &format!(
            "{} {what}: {}",
            c::red("✕"),
            error.unwrap_or("unknown error")
        ),
        &[],
    );
}

/// True when this is the end of something that said it started; starts it when it is running.
fn ended(id: &str, state: RunState, what: &str, since: i64) -> bool {
    if state == RunState::Running {
        if status().running.insert(id.to_owned()) {
            log(&format!("{} {what}", c::dim("·")), &[]);
            busy(what, since);
        }
        return false;
    }
    if !status().running.remove(id) {
        return false;
    }
    idle();
    true
}

fn job(j: &Job) {
    let what = match (&j.kind, &j.at) {
        (JobKind::Review, _) => "AI reviewing the diff".to_owned(),
        (JobKind::Guide, _) => "AI ordering the files".to_owned(),
        (JobKind::Learn, _) => "AI reading past reviews".to_owned(),
        (JobKind::Ask, at) => {
            let place = at.as_ref().map_or(String::new(), |a| {
                let end = if a.end == a.start {
                    String::new()
                } else {
                    format!("-{}", a.end)
                };
                format!("{}:{}{end}", a.path, a.start)
            });
            format!("AI answering about {place}")
        }
    };
    if !ended(&j.id, j.state, &what, j.started_at) {
        return;
    }
    let took = took(j.started_at, j.ended_at);
    match (j.state, &j.kind) {
        (RunState::Stopped, _) => log(&format!("{} stopped {took}", c::dim("·")), &[]),
        (RunState::Failed, kind) => failed(
            match kind {
                JobKind::Review => "co-review",
                JobKind::Guide => "guide",
                JobKind::Ask => "question",
                JobKind::Learn => "reading past reviews",
            },
            j.error.as_deref(),
        ),
        (_, JobKind::Guide) => log(&format!("{} ordered the files {took}", c::green("✓")), &[]),
        (_, JobKind::Ask) => log(&format!("{} answered {took}", c::green("✓")), &[]),
        (_, JobKind::Learn) => log(
            &format!(
                "{} added {} to REVIEW.md {took}",
                c::green("✓"),
                plural(j.found, "rule", "rules")
            ),
            &[],
        ),
        (_, JobKind::Review) => {
            let dropped = if j.dropped.is_empty() {
                String::new()
            } else {
                c::dim(&format!(" · {} dropped by checks", j.dropped.len()))
            };
            // An empty review still says what it read.
            let read = j.report.as_ref().map_or(String::new(), |r| {
                format!(
                    "read {} of {} · ",
                    r.covered.len(),
                    plural(r.files, "file", "files")
                )
            });
            log(
                &format!(
                    "{} {read}proposed {}{dropped} {took}",
                    c::green("✓"),
                    plural(j.found, "comment", "comments")
                ),
                &[],
            );
        }
    }
}

fn run(r: &AgentRun) {
    let what = format!(
        "AI applying {}",
        plural(r.drafts.len(), "comment", "comments")
    );
    if !ended(&r.id, r.state, &what, r.started_at) {
        return;
    }
    let took = took(r.started_at, r.ended_at);
    match r.state {
        RunState::Stopped => log(
            &format!("{} stopped; what AI changed is kept {took}", c::dim("·")),
            &[],
        ),
        RunState::Failed => failed("apply", r.error.as_deref()),
        _ => {
            let done = r
                .outcomes
                .iter()
                .filter(|o| o.status == OutcomeStatus::Done)
                .count();
            let files = plural(r.files.len(), "file", "files");
            log(
                &format!(
                    "{} applied {done} of {} · {files} changed {took}",
                    c::green("✓"),
                    r.drafts.len()
                ),
                &[],
            );
        }
    }
}

/// What the agent is doing, as a line in the terminal: a line when a pass starts and ends, its
/// tools on the status line.
pub fn agent(event: &LiveEvent) {
    match event {
        LiveEvent::Job { job: j } => job(j),
        LiveEvent::Run { run: r } => run(r),
        LiveEvent::Tool { tool, target } => {
            if let Some(a) = &mut status().activity {
                format!("{tool} {target}").trim().clone_into(&mut a.detail);
            } else {
                return;
            }
            redraw();
        }
        _ => {}
    }
}
