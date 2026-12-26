//! What each notification says, and whether your settings let it be shown: pure, so the
//! daemon's `Notifier` (which delivers them) and a review's own tasks share it. A review tells nit
//! through its handle ([`Nit`]), which the daemon gives it when it opens.

use std::collections::HashSet;

use serde_json::Value;

use nit_app::conf::settings::Notifications;
use nit_app::text::plural;
use nit_repo::github::read::WaitingPullRequest;
use nit_repo::github::types::{CheckState, ThreadComment};
use nit_repo::github::{Ready, State};

/// What a review may tell the nit that holds it: handed to the review as it opens.
pub struct Nit {
    /// Shows a notification, as your settings allow; false when it wasn't shown.
    pub notify: Box<dyn Fn(&Note) -> bool + Send + Sync>,
}

/// What a notification is about, which is the switch in Settings that turns it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A newer nit is out.
    Update,
    /// A co-review, a reading order or an apply run finished or failed.
    Ai,
    /// A pull request asks for your review.
    ReviewRequest,
    /// A pull request you have open in nit: checks red, new comments, a new push.
    PullRequest,
    /// Asked for from Settings: shown whatever the switches say.
    Test,
}

/// One notification: what it says, where a click goes in nit (a path: `/`, `/r/<id>/`), and the
/// key it is said once by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub kind: Kind,
    pub key: String,
    pub title: String,
    pub body: String,
    pub to: String,
}

/// Whether your settings let this kind be shown.
#[must_use]
pub fn allowed(settings: &Notifications, kind: Kind) -> bool {
    match kind {
        Kind::Test => true,
        Kind::Update => settings.enabled && settings.updates,
        Kind::Ai => settings.enabled && settings.ai,
        Kind::ReviewRequest => settings.enabled && settings.review_requests,
        Kind::PullRequest => settings.enabled && settings.pull_requests,
    }
}

/// The review a notification is about: its id (where a click goes) and how it reads.
#[derive(Debug, Clone, Copy)]
pub struct Review<'a> {
    pub id: &'a str,
    /// "branch → base", or the pull request's title.
    pub label: &'a str,
}

impl Review<'_> {
    fn to(&self) -> String {
        crate::this_nit::review_path(self.id)
    }
}

/// An AI job or apply run that ended, from a review's live event: co-review, reading order and
/// applying comments, the long ones you walk away from. A question is answered where you asked
/// it, and one you stopped needs no word.
#[must_use]
pub fn ai_note(event: &Value, review: Review<'_>) -> Option<Note> {
    let (id, state, title, body) = match event["type"].as_str()? {
        "job" => {
            let job = &event["job"];
            let state = job["state"].as_str()?;
            let what = match job["kind"].as_str()? {
                "review" => "Co-review",
                "guide" => "Reading order",
                _ => return None,
            };
            let found = usize::try_from(job["found"].as_u64().unwrap_or(0)).unwrap_or(0);
            let (title, body) = match (state, what) {
                ("done", "Co-review") => (
                    "Co-review finished".to_owned(),
                    format!(
                        "{} · {}",
                        plural(found, "finding", "findings"),
                        review.label
                    ),
                ),
                ("done", _) => ("Reading order ready".to_owned(), review.label.to_owned()),
                ("failed", _) => (
                    format!("{what} failed"),
                    job["error"].as_str().unwrap_or(review.label).to_owned(),
                ),
                _ => return None,
            };
            (job["id"].as_str()?, state, title, body)
        }
        "run" => {
            let run = &event["run"];
            let state = run["state"].as_str()?;
            let drafts = run["drafts"].as_array().map_or(0, Vec::len);
            let (title, body) = match state {
                "done" => (
                    "Comments applied".to_owned(),
                    format!(
                        "{} · {}",
                        plural(drafts, "comment", "comments"),
                        review.label
                    ),
                ),
                "failed" => (
                    "Applying comments failed".to_owned(),
                    run["error"].as_str().unwrap_or(review.label).to_owned(),
                ),
                _ => return None,
            };
            (run["id"].as_str()?, state, title, body)
        }
        _ => return None,
    };
    Some(Note {
        kind: Kind::Ai,
        key: format!("ai:{id}:{state}"),
        title,
        body,
        to: review.to(),
    })
}

/// Every comment on a pull request's threads.
fn comments(state: &Ready) -> impl Iterator<Item = &ThreadComment> {
    state.threads.iter().flat_map(|t| &t.comments)
}

/// What changed on a pull request you have open in nit, between two looks at it: its checks
/// finished with a failure, others commented, or its head moved.
#[must_use]
pub fn pr_notes(before: &State, after: &State, review: Review<'_>) -> Vec<Note> {
    let (Some(before), Some(after)) = (before.ready(), after.ready()) else {
        return Vec::new();
    };
    let number = after.pr.number;
    let title = Some(after.pr.title.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or(review.label);
    let head = after.pr.head_sha.as_str();
    let note = |what: &str, key: String, line: String| Note {
        kind: Kind::PullRequest,
        key: format!("pr:{}:{key}", review.id),
        title: format!("{what} #{number}"),
        body: line,
        to: review.to(),
    };
    let mut notes = Vec::new();
    let pushed = before.pr.head_sha != after.pr.head_sha;
    if pushed && !head.is_empty() {
        notes.push(note(
            "New commits on",
            format!("push:{head}"),
            title.to_owned(),
        ));
    }
    let finished =
        !after.checks.is_empty() && after.checks.iter().all(|c| c.state != CheckState::Pending);
    let failed: Vec<&str> = after
        .checks
        .iter()
        .filter(|c| c.state == CheckState::Failure)
        .map(|c| c.name.as_str())
        .collect();
    let was_running = before.checks.iter().any(|c| c.state == CheckState::Pending);
    if finished && !failed.is_empty() && (was_running || pushed) {
        notes.push(note(
            "Checks failed on",
            format!("checks:{head}"),
            format!("{} · {title}", failed.join(", ")),
        ));
    }
    let seen: HashSet<&str> = comments(before).map(|c| c.id.as_str()).collect();
    let new: Vec<&ThreadComment> = comments(after)
        .filter(|c| !seen.contains(c.id.as_str()) && c.author != after.viewer)
        .collect();
    if let Some(last) = new.last() {
        let what = if new.len() == 1 {
            "New comment on".to_owned()
        } else {
            format!("{} new comments on", new.len())
        };
        let first_line = last.body.lines().next().unwrap_or_default();
        notes.push(note(
            &what,
            format!("comment:{}", last.id),
            format!("{}: {first_line}", last.author),
        ));
    }
    notes
}

/// The pull requests that ask for your review and haven't been said (`said` answers by key), as
/// notifications, each with the keys it accounts for. The first look after nit starts (`after_start`)
/// says what came while it wasn't running as one summary, when there is more than one.
#[must_use]
pub fn waiting_notes(
    prs: &[WaitingPullRequest],
    said: impl Fn(&str) -> bool,
    after_start: bool,
) -> Vec<(Note, Vec<String>)> {
    let key = |pr: &WaitingPullRequest| format!("waiting:{}", pr.url);
    let new: Vec<&WaitingPullRequest> = prs.iter().filter(|pr| !said(&key(pr))).collect();
    let short = |pr: &WaitingPullRequest| format!("{} #{}", pr.repo, pr.number);
    if after_start && new.len() > 1 {
        let keys: Vec<String> = new.iter().map(|pr| key(pr)).collect();
        let note = Note {
            kind: Kind::ReviewRequest,
            key: format!("waiting:summary:{}", keys.join(",")),
            title: format!("{} pull requests wait for your review", new.len()),
            body: new
                .iter()
                .map(|pr| short(pr))
                .collect::<Vec<_>>()
                .join(", "),
            to: "/".into(),
        };
        return vec![(note, keys)];
    }
    new.into_iter()
        .map(|pr| {
            let note = Note {
                kind: Kind::ReviewRequest,
                key: key(pr),
                title: format!("Review requested: {}", pr.title),
                body: format!("{} · {}", short(pr), pr.author),
                to: "/".into(),
            };
            let keys = vec![note.key.clone()];
            (note, keys)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nit_app::types::Side;
    use nit_repo::github::types::{Check, Thread, ThreadSubject};
    use nit_repo::github::{Local, PrState};
    use serde_json::json;

    #[test]
    fn every_kind_is_on_by_default_and_each_has_its_own_switch_under_one_for_all() {
        let mut s = Notifications::default();
        for kind in [
            Kind::Update,
            Kind::Ai,
            Kind::ReviewRequest,
            Kind::PullRequest,
        ] {
            assert!(allowed(&s, kind), "{kind:?}");
        }
        s.pull_requests = false;
        assert!(!allowed(&s, Kind::PullRequest));
        assert!(allowed(&s, Kind::Ai));
        s.enabled = false;
        assert!(!allowed(&s, Kind::Update));
        // Asked for from Settings: shown however the switches are.
        assert!(allowed(&s, Kind::Test));
    }

    fn review() -> Review<'static> {
        Review {
            id: "abc",
            label: "fix/cart-rounding → main",
        }
    }

    #[test]
    fn an_ai_job_that_ended_is_said_once_by_its_id_and_how_it_ended() {
        let done = json!({ "type": "job", "job": { "id": "j1", "kind": "review", "state": "done", "found": 3 } });
        let note = ai_note(&done, review()).unwrap();
        assert_eq!(note.kind, Kind::Ai);
        assert_eq!(note.key, "ai:j1:done");
        assert_eq!(note.title, "Co-review finished");
        assert_eq!(note.body, "3 findings · fix/cart-rounding → main");
        assert_eq!(note.to, "/r/abc/");
        let one = json!({ "type": "job", "job": { "id": "j1", "kind": "review", "state": "done", "found": 1 } });
        assert_eq!(
            ai_note(&one, review()).unwrap().body,
            "1 finding · fix/cart-rounding → main"
        );
        let guide = json!({ "type": "job", "job": { "id": "j2", "kind": "guide", "state": "done", "found": 0 } });
        assert_eq!(
            ai_note(&guide, review()).unwrap().title,
            "Reading order ready"
        );
        let failed = json!({ "type": "job", "job": { "id": "j3", "kind": "review", "state": "failed", "error": "Claude stopped" } });
        let note = ai_note(&failed, review()).unwrap();
        assert_eq!(
            (note.title.as_str(), note.body.as_str()),
            ("Co-review failed", "Claude stopped")
        );
        let applied =
            json!({ "type": "run", "run": { "id": "r1", "state": "done", "drafts": ["a", "b"] } });
        let note = ai_note(&applied, review()).unwrap();
        assert_eq!(
            (note.title.as_str(), note.key.as_str()),
            ("Comments applied", "ai:r1:done")
        );
        assert_eq!(note.body, "2 comments · fix/cart-rounding → main");
        // Still running, a question (answered in the page, where you asked it), or stopped by you: nothing.
        for quiet in [
            json!({ "type": "job", "job": { "id": "j4", "kind": "review", "state": "running" } }),
            json!({ "type": "job", "job": { "id": "j5", "kind": "ask", "state": "done" } }),
            json!({ "type": "job", "job": { "id": "j6", "kind": "review", "state": "stopped" } }),
            json!({ "type": "delta", "text": "…" }),
        ] {
            assert_eq!(ai_note(&quiet, review()), None, "{quiet}");
        }
    }

    fn pr(head: &str, checks: &[(&str, CheckState)], comments: &[(&str, &str, &str)]) -> State {
        let comment = |&(id, author, body): &(&str, &str, &str)| ThreadComment {
            id: id.into(),
            author: author.into(),
            avatar: None,
            body: body.into(),
            created_at: String::new(),
            url: String::new(),
        };
        let thread = Thread {
            id: "t1".into(),
            path: "cart.ts".into(),
            side: Side::Additions,
            line: Some(1),
            start_line: None,
            subject: ThreadSubject::Line,
            resolved: false,
            outdated: false,
            comments: comments.iter().map(comment).collect(),
        };
        State::Ready(Box::new(Ready {
            pr: PrState {
                id: "p1".into(),
                number: 7,
                title: "Round cart totals".into(),
                url: String::new(),
                state: "OPEN".into(),
                head_sha: head.into(),
                base: None,
                merge_base: None,
            },
            viewer: "me".into(),
            threads: vec![thread],
            body: String::new(),
            author: None,
            draft: false,
            opened_at: None,
            checks: checks
                .iter()
                .map(|&(name, state)| Check {
                    name: name.into(),
                    state,
                    url: None,
                    summary: None,
                })
                .collect(),
            annotations: Vec::new(),
            decision: None,
            my_review: None,
            local: Local {
                head_sha: head.into(),
                dirty: false,
            },
        }))
    }

    #[test]
    fn a_pull_request_says_checks_that_went_red_new_comments_from_others_and_a_push() {
        use CheckState::{Failure as F, Pending as P, Success as S};
        let before = pr(
            "a1",
            &[("Test", P), ("Lint", S)],
            &[("c1", "mira", "Looks good")],
        );
        let red = pr(
            "a1",
            &[("Test", F), ("Lint", S)],
            &[("c1", "mira", "Looks good")],
        );
        let notes = pr_notes(&before, &red, review());
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Checks failed on #7");
        assert_eq!(notes[0].body, "Test · Round cart totals");
        assert_eq!(notes[0].key, "pr:abc:checks:a1");
        // Still running, or all green: nothing.
        let running = pr("a1", &[("Test", F), ("Lint", P)], &[]);
        assert!(pr_notes(&before, &running, review())
            .iter()
            .all(|n| !n.key.contains("checks")));
        let green = pr(
            "a1",
            &[("Test", S), ("Lint", S)],
            &[("c1", "mira", "Looks good")],
        );
        assert_eq!(pr_notes(&before, &green, review()), []);

        // Comments: only others', counted once each.
        let talk = pr(
            "a1",
            &[("Test", P), ("Lint", S)],
            &[
                ("c1", "mira", "Looks good"),
                ("c2", "me", "Thanks"),
                ("c3", "jonas", "Can this be a const?\nIt reads twice."),
            ],
        );
        let notes = pr_notes(&before, &talk, review());
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "New comment on #7");
        assert_eq!(notes[0].body, "jonas: Can this be a const?");
        assert_eq!(notes[0].key, "pr:abc:comment:c3");

        // A push: the head moved.
        let pushed = pr("b2", &[("Test", P)], &[("c1", "mira", "Looks good")]);
        let notes = pr_notes(&before, &pushed, review());
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "New commits on #7");
        assert_eq!(notes[0].key, "pr:abc:push:b2");
        assert_eq!(notes[0].kind, Kind::PullRequest);

        // Not ready (signed out, no pull request): nothing either way.
        let signed_out = State::Unavailable(nit_repo::github::Unavailable {
            reason: "Not signed in".into(),
            cause: nit_repo::github::Cause::SignedOut,
        });
        assert_eq!(pr_notes(&signed_out, &red, review()), []);
    }

    #[test]
    fn review_requests_are_said_one_by_one_and_after_a_restart_as_one_summary() {
        let pr = |repo: &str, number: u64, title: &str, author: &str| WaitingPullRequest {
            repo: repo.into(),
            number,
            title: title.into(),
            url: format!("https://github.com/{repo}/pull/{number}"),
            author: author.into(),
            updated_at: String::new(),
            draft: false,
            body: None,
            your_review: None,
            clone: None,
            web: None,
            review: None,
        };
        let prs = [
            pr("acme/shop", 418, "Round cart totals", "mira"),
            pr("acme/billing", 97, "Tax codes", "jonas"),
        ];
        let said = |_: &str| false;
        let one = waiting_notes(&prs[..1], said, false);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0.title, "Review requested: Round cart totals");
        assert_eq!(one[0].0.body, "acme/shop #418 · mira");
        assert_eq!(
            one[0].0.key,
            "waiting:https://github.com/acme/shop/pull/418"
        );
        assert_eq!(one[0].1, ["waiting:https://github.com/acme/shop/pull/418"]);
        // Two at once while nit runs: one each.
        assert_eq!(waiting_notes(&prs, said, false).len(), 2);
        // The first look after nit starts: what came while it wasn't running is one summary,
        // which accounts for each.
        let summary = waiting_notes(&prs, said, true);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].0.title, "2 pull requests wait for your review");
        assert_eq!(summary[0].0.body, "acme/shop #418, acme/billing #97");
        assert_eq!(summary[0].1.len(), 2);
        // What was said before is not said again.
        let first_said = |k: &str| k.ends_with("/418");
        let rest = waiting_notes(&prs, first_said, true);
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].0.title, "Review requested: Tax codes");
        assert_eq!(rest[0].0.to, "/");
    }
}
