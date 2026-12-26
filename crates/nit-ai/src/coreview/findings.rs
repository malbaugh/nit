//! What comes back from a co-review: its parts merged, what it leaves open, and each finding
//! checked against the change before it becomes a draft.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::LazyLock;

use nit_app::types::{
    Cleared, Draft, Dropped, FileCategory, Place, Proposal, Severity, Side, Verdict,
};
use nit_code::patch::{hunk_ranges, Hunks};
use nit_repo::github::types::Thread;
use regex::Regex;

use super::account::note;
use super::{set_aside, MAX_NITS};
use crate::guidelines::{quote_holds, Guidelines};
use crate::place::{anchor, read_side, Sides, Spot};
use crate::prompt::{squash, unxml};
use crate::schema::{CommentLabel, Finding, Findings, Kind, ReviewSide};

/// How many more turns a reviewer gets to check what its report left open: an answer of "couldn't
/// check" is not a review, so nit sends it back with what's open, and again while that helps.
pub const CLOSING_TURNS: usize = 2;

/// What a reviewer's answer leaves open, each as a line for the turn that sends it back: what it
/// put in `unchecked`, and each of its part's `files` it neither covered nor said it couldn't read
/// (files nit sets aside, generated and docs, aren't asked for). Empty when it checked it all.
#[must_use]
pub fn open(
    answer: &Findings,
    files: &[String],
    categories: &BTreeMap<String, FileCategory>,
) -> Vec<String> {
    let mut open: Vec<String> = answer
        .unchecked
        .iter()
        .filter_map(|u| {
            let what = u.what.trim();
            let at = u
                .path
                .as_ref()
                .map_or(String::new(), |p| format!("`{p}`: "));
            (!what.is_empty()).then(|| format!("{at}{what}"))
        })
        .collect();
    let said = |path: &str| {
        answer.covered.iter().any(|c| c.path == path)
            || answer
                .unchecked
                .iter()
                .any(|u| u.path.as_deref() == Some(path))
    };
    for file in files {
        if set_aside(file, categories).is_none() && !said(file) {
            open.push(format!(
                "`{file}`: changed, and your report doesn't say you read it."
            ));
        }
    }
    open
}

/// The turn that sends a reviewer back to check what its report left `open`.
#[must_use]
pub fn closing_turn(open: &[String]) -> String {
    let items = open.join("\n- ");
    format!(
        "Your report isn't finished: nit doesn't take \"couldn't check\" for what its tools reach. These are open:\n- {items}\n\nCheck each one now. A definition or a type is one `symbol` call (`show: [\"definition\"]` or `[\"type\"]`), its callers another (`show: [\"callers\"]`); `read` gives the lines, `search` a value or a sibling, `impact` what a change reaches, `checks` the pull request's CI. CI whose checks all passed or were skipped is green: say its counts in traced. A claim from someone else is settled by reading the code it points at.\n\nThen answer with only what this turn adds: the findings it turned up, and the covered files, traces and clears that settle each item. Put an item in unchecked again only when no tool reaches it (a check still running, code outside this checkout), with what you tried."
    )
}

/// `before` with what its closing turn (`after`) added: the lists joined, a finding `before`
/// already has on that line left out, and `unchecked` what is still open after it.
#[must_use]
pub fn closed(mut before: Findings, after: Findings) -> Findings {
    let had: Vec<(String, i64)> = before
        .findings
        .iter()
        .map(|f| (f.path.clone(), f.line))
        .collect();
    before.findings.extend(
        after
            .findings
            .into_iter()
            .filter(|f| !had.contains(&(f.path.clone(), f.line))),
    );
    before.covered.extend(after.covered);
    before.traced.extend(after.traced);
    before.cleared.extend(after.cleared);
    before.resolved.extend(after.resolved);
    before.structure.notes.extend(after.structure.notes);
    before.unchecked = after.unchecked;
    before
}

/// A review's reviewers' answers as one, and the reviewer that raised each of its findings.
#[derive(Debug, Default)]
pub struct Merged {
    pub answer: Findings,
    /// For each of `answer.findings`, the reviewer (its place in the answers) that raised it.
    pub reviewer: Vec<usize>,
}

/// The answers of a review's reviewers as one: their lists joined, their one-line summaries too,
/// and each finding marked with the reviewer that raised it.
#[must_use]
pub fn merged(answers: Vec<Findings>) -> Merged {
    let joined = |texts: Vec<&str>| -> String {
        texts
            .into_iter()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let summary = joined(answers.iter().map(|a| a.summary.as_str()).collect());
    let said = joined(answers.iter().map(|a| a.structure.said.as_str()).collect());
    let mut out = Merged::default();
    for (i, a) in answers.into_iter().enumerate() {
        out.reviewer
            .extend(std::iter::repeat_n(i, a.findings.len()));
        out.answer.findings.extend(a.findings);
        out.answer.covered.extend(a.covered);
        out.answer.traced.extend(a.traced);
        out.answer.cleared.extend(a.cleared);
        out.answer.unchecked.extend(a.unchecked);
        out.answer.resolved.extend(a.resolved);
        out.answer.structure.notes.extend(a.structure.notes);
    }
    out.answer.summary = summary;
    out.answer.structure.said = said;
    out
}

static LOCATION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^`?([A-Za-z0-9_@./+-]+?):([0-9]+(?:-[0-9]+)?)").ok());

/// What the checks on a co-review's findings need.
pub struct Review<'a> {
    pub patch: &'a str,
    pub guidelines: &'a Guidelines,
    pub existing: &'a [Draft],
    /// The pull request's threads at their lines here: a finding on one of their lines is said.
    pub posted: &'a [Thread],
    /// `git ls-files`
    pub files: &'a [String],
    pub nits: bool,
    /// The most findings kept: [`most_findings`] for the parts it was reviewed in.
    pub most: usize,
    /// Where to read a file: the working tree (additions) and the merge base (deletions).
    pub root: &'a Path,
    pub merge_base: &'a str,
}

/// The findings of the reviewers' answer that survive nit's checks, as proposed drafts, and the
/// ones dropped with why.
pub async fn proposals(found: &Merged, review: &Review<'_>) -> (Vec<Draft>, Vec<Dropped>) {
    let (root, merge_base) = (review.root, review.merge_base);
    check(found, review, |side: Side, path: String| {
        read_side(root, merge_base, side, path)
    })
    .await
}

/// `proposals`, with the file as the diff shows it on a side read through `text`.
pub(super) async fn check<F, Fut>(
    found: &Merged,
    review: &Review<'_>,
    text: F,
) -> (Vec<Draft>, Vec<Dropped>)
where
    F: Fn(Side, String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let ranges = hunk_ranges(review.patch);
    let sides = Sides::new(text);
    let mut drafts: Vec<(usize, Draft)> = Vec::new();
    let mut dropped: Vec<Dropped> = Vec::new();

    for (i, f) in found.answer.findings.iter().enumerate() {
        let reviewer = found.reviewer.get(i).copied().unwrap_or_default();
        match vet(f, review, &ranges, &sides).await {
            Ok(d) => drafts.push((reviewer, d)),
            Err(reason) => dropped.push(Dropped {
                reason: reason.to_string(),
                body: format!("{}:{} {}", f.path, f.line, f.body),
            }),
        }
    }

    // Caps after the checks: important first, then what the reviewer read the evidence for.
    let max_nits = if review.nits { MAX_NITS } else { 0 };
    drafts.sort_by_key(|(_, d)| {
        let p = d.proposal.as_ref();
        (
            p.map(|p| p.severity) != Some(Severity::Important),
            p.map(|p| p.verdict) != Some(Verdict::Confirmed),
        )
    });
    let mut kept: Vec<(usize, Draft)> = Vec::new();
    let mut nits = 0;
    for (reviewer, d) in drafts {
        // Reviewers read the same lines from different angles, and two of them on one line are
        // most often one bug seen twice. One reviewer's two comments on a line are two.
        if kept
            .iter()
            .any(|(r, k)| *r != reviewer && k.path == d.path && k.side == d.side && k.end == d.end)
        {
            dropped.push(Dropped {
                reason: "another reviewer has a comment on that line".to_string(),
                body: format!("{}:{} {}", d.path, d.end, d.body),
            });
            continue;
        }
        let nit = d
            .proposal
            .as_ref()
            .is_some_and(|p| p.severity == Severity::Nit);
        if kept.len() >= review.most || (nit && nits >= max_nits) {
            let reason = if nit && max_nits == 0 {
                "nitpicks are off in settings".to_string()
            } else {
                format!("over the limit of {} ({max_nits} nits)", review.most)
            };
            dropped.push(Dropped {
                reason,
                body: format!("{}:{} {}", d.path, d.end, d.body),
            });
            continue;
        }
        if nit {
            nits += 1;
        }
        kept.push((reviewer, d));
    }
    (kept.into_iter().map(|(_, d)| d).collect(), dropped)
}

/// One finding as a proposed draft, or why it was dropped.
async fn vet<F, Fut>(
    f: &Finding,
    review: &Review<'_>,
    ranges: &[(String, Hunks)],
    sides: &Sides<F>,
) -> Result<Draft, &'static str>
where
    F: Fn(Side, String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let side = match f.side {
        ReviewSide::Left => Side::Deletions,
        ReviewSide::Right => Side::Additions,
    };
    let spot = Spot::on(ranges, side, &f.path).ok_or("not a file in this diff")?;
    let content = sides
        .read(side, spot.read)
        .await
        .ok_or("couldn't read the file")?;
    // The anchor text must match the line; if the number is a little off, find the line nearby.
    let lines: Vec<&str> = content.split('\n').collect();
    let at = |n: i64| {
        usize::try_from(n - 1)
            .ok()
            .and_then(|i| lines.get(i))
            .copied()
            .unwrap_or_default()
    };
    // As the file has it, or as the prompt escaped it.
    let want = [squash(&f.anchor_text), squash(&unxml(&f.anchor_text))];
    let fits = |n: i64| !want[0].is_empty() && want.contains(&squash(at(n)));
    let mut line = f.line;
    if !fits(line) {
        let len = i64::try_from(lines.len()).unwrap_or(i64::MAX);
        let mut near: Vec<i64> = (f.line.saturating_sub(30).max(1)
            ..=len.min(f.line.saturating_add(30)))
            .filter(|&i| fits(i))
            .collect();
        near.sort_by_key(|i| (i - f.line).abs());
        line = near
            .first()
            .copied()
            .ok_or("its line doesn't match the file")?;
    }
    let span = f.line.saturating_sub(f.start_line).clamp(0, 30);
    let (first, _) = spot
        .hunk(line, line)
        .ok_or("outside the lines this pull request changes")?;
    // GitHub takes a comment only on lines of one hunk.
    let start = (line - span).max(first);
    if f.guideline
        .as_ref()
        .is_some_and(|g| !quote_holds(review.guidelines, &g.file, &g.quote, &f.path))
    {
        return Err("the guideline it quotes doesn't say that, or doesn't apply here");
    }
    let (start, end) = (
        u32::try_from(start).unwrap_or(0),
        u32::try_from(line).unwrap_or(0),
    );
    if review
        .existing
        .iter()
        .any(|d| d.path == spot.path && d.side == side && d.end == end)
    {
        return Err("you already have a comment on that line");
    }
    if review.posted.iter().any(|t| {
        t.path == spot.path
            && t.side == side
            && !t.outdated
            && t.line
                .is_some_and(|l| (t.start_line.unwrap_or(l)..=l).contains(&end))
    }) {
        return Err("the pull request already has a comment on that line");
    }
    let at = Place {
        path: spot.path.to_owned(),
        side,
        start,
        end,
    };
    Ok(draft(f, at, anchor(&content, start, end), review.files))
}

/// A finding that passed the checks, as a proposed draft on lines `start..=end`.
fn draft(f: &Finding, at: Place, anchor: Vec<String>, files: &[String]) -> Draft {
    let label = if f.verdict == Verdict::Plausible {
        CommentLabel::Question
    } else {
        f.label.said(f.blocking)
    };
    // The label is nit's to write: one the agent put in the body goes.
    let (_, body) = CommentLabel::split(&f.body);
    let mut evidence: Vec<String> = Vec::new();
    for e in f.evidence.iter().filter_map(|e| location(e, files)) {
        if !evidence.contains(&e) {
            evidence.push(e);
        }
    }
    evidence.truncate(6);
    let suggestion = (at.side == Side::Additions)
        .then(|| f.suggestion.clone())
        .flatten();
    let proposal = Proposal {
        trigger: f
            .trigger
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        evidence,
        guideline: f.guideline.clone(),
        kind: (f.kind == Kind::Structure).then_some(Kind::Structure),
        ..Proposal::new(f.verdict, f.severity)
    };
    let body = format!("{}: {}", label.word(), body.trim());
    Draft {
        suggestion,
        ..Draft::proposed(at, anchor, body, proposal)
    }
}

/// What the co-review made of each scanner's finding it was given, matched by the rule it was
/// asked to name: one that a proposal names matters, in the proposal's words; one it cleared
/// doesn't, for the reason it gave (the cleared item at the finding's own path first). A finding
/// it said nothing of gets no verdict. Each verdict is one finding's, by its scanner, path and
/// rule: two scanners that found the same rule each get theirs. Read from its whole answer, not
/// the account it keeps.
#[must_use]
pub fn security_verdicts(
    out: &Findings,
    drafts: &[Draft],
    scanned: &[nit_app::types::SecurityFinding],
) -> Vec<nit_app::types::SecurityVerdict> {
    let names = |text: &str, rule: &str| text.to_lowercase().contains(&rule.to_lowercase());
    let cleared = &out.cleared;
    let mut verdicts: Vec<nit_app::types::SecurityVerdict> = Vec::new();
    for f in scanned {
        if f.rule.trim().is_empty()
            || verdicts
                .iter()
                .any(|v| v.scanner == f.scanner && v.path == f.path && v.rule == f.rule)
        {
            continue;
        }
        let proposal = drafts.iter().find(|d| names(&d.body, &f.rule)).map(|d| {
            let said = d.body.split_once(": ").map_or(d.body.as_str(), |(_, b)| b);
            (true, note(said))
        });
        let let_go = || {
            let about = |c: &&Cleared| names(&c.concern, &f.rule) || names(&c.why, &f.rule);
            cleared
                .iter()
                .filter(about)
                .find(|c| c.path == f.path)
                .or_else(|| cleared.iter().find(about))
                .map(|c| (false, note(&c.why)))
        };
        if let Some((matters, why)) = proposal.or_else(let_go) {
            verdicts.push(nit_app::types::SecurityVerdict {
                scanner: f.scanner.clone(),
                path: f.path.clone(),
                rule: f.rule.clone(),
                matters,
                why,
            });
        }
    }
    verdicts
}

/// Evidence as `path:line` or `path:a-b` only; a bare name resolves when exactly one tracked file
/// has it.
pub(super) fn location(e: &str, files: &[String]) -> Option<String> {
    let m = LOCATION.as_ref()?.captures(e.trim())?;
    let mut path = &m[1];
    if !path.contains('/') {
        let mut hits = files.iter().filter(|f| f.rsplit('/').next() == Some(path));
        let (Some(only), None) = (hits.next(), hits.next()) else {
            return None;
        };
        path = only;
    }
    Some(format!("{path}:{}", &m[2]))
}

/// The earlier findings the answer's `resolved` names, each once; an id it wasn't shown is no one's.
#[must_use]
pub fn resolved_by<'a>(answer: &Findings, earlier: &'a [Draft]) -> Vec<&'a Draft> {
    earlier
        .iter()
        .filter(|d| answer.resolved.contains(&d.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use nit_app::types::{Draft, Severity, Side, Unchecked, Verdict};
    use serde_json::json;

    use super::*;
    use crate::coreview::tests::{
        at, finding, found, found_by, guidelines, place, run, run_merged, scanned, typed, FILE,
        PATCH,
    };
    use crate::coreview::MAX_FINDINGS;
    use crate::schema::{Findings, Kind};

    /// A structure finding is a comment like any other, marked so the reviewer can tell it from
    /// a bug.
    #[tokio::test]
    async fn a_structure_finding_is_marked() {
        let structure =
            finding(json!({"kind": "structure", "label": "suggestion", "blocking": false}));
        let (drafts, _) = run(vec![structure, finding(json!({"kind": "behaviour"}))], &[]).await;
        let kinds: Vec<Option<Kind>> = drafts
            .iter()
            .map(|d| d.proposal.as_ref().unwrap().kind)
            .collect();
        assert!(kinds.contains(&Some(Kind::Structure)), "{kinds:?}");
        assert!(kinds.contains(&None), "{kinds:?}");
    }

    #[tokio::test]
    async fn a_sound_finding_becomes_a_proposed_draft_with_its_label_and_evidence() {
        let (drafts, dropped) = run(vec![finding(json!({}))], &[]).await;
        assert_eq!(dropped, []);
        assert_eq!(drafts.len(), 1);
        let d = &drafts[0];
        assert_eq!(
            (d.path.as_str(), d.side, d.start, d.end),
            ("src/pay.ts", Side::Additions, 4, 4)
        );
        assert_eq!(
            d.body,
            "blocking: Callers already pass cents, so this charges 100×."
        );
        assert_eq!(d.anchor, ["  return amount * 100;"]);
        assert_eq!(
            d.proposal.as_ref().unwrap().trigger.as_deref(),
            Some("pay(500) charges $500 instead of $5")
        );
        assert_eq!(d.suggestion.as_deref(), Some("  return amount;"));
    }

    /// The findings on a file read it once, however many there are: a removed line is a
    /// `git show`.
    #[tokio::test]
    async fn many_findings_on_a_file_read_it_once() {
        let g = guidelines();
        let review = Review {
            patch: PATCH,
            guidelines: &g,
            existing: &[],
            posted: &[],
            files: &[],
            nits: true,
            most: 200,
            root: Path::new("/nowhere"),
            merge_base: "main",
        };
        let many: Vec<_> = (0..200)
            .map(|i| finding(json!({ "body": format!("{i}") })))
            .collect();
        let reads = std::sync::atomic::AtomicUsize::new(0);
        let (drafts, _) = check(&found(many), &review, |_, _| {
            reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            async { Some(FILE.to_owned()) }
        })
        .await;
        assert_ne!(drafts, []);
        assert_eq!(reads.into_inner(), 1);
    }

    #[tokio::test]
    async fn a_line_number_thats_off_moves_to_the_line_whose_text_matches() {
        let (drafts, _) = run(vec![finding(json!({ "line": 5, "start_line": 5 }))], &[]).await;
        assert_eq!(drafts[0].end, 4);
    }

    /// A thread on `src/pay.ts`, on added lines `start..=line`.
    fn posted(start: u32, line: u32, outdated: bool) -> Thread {
        Thread {
            id: "t".into(),
            path: "src/pay.ts".into(),
            side: Side::Additions,
            line: Some(line),
            start_line: (start < line).then_some(start),
            subject: nit_repo::github::types::ThreadSubject::Line,
            resolved: false,
            outdated,
            comments: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_finding_on_lines_the_pull_request_already_has_a_comment_on_is_left_out() {
        let g = guidelines();
        let with = |threads: Vec<Thread>| {
            let g = &g;
            async move {
                let review = Review {
                    patch: PATCH,
                    guidelines: g,
                    existing: &[],
                    posted: &threads,
                    files: &[],
                    nits: true,
                    most: MAX_FINDINGS,
                    root: Path::new("/nowhere"),
                    merge_base: "main",
                };
                check(
                    &found(vec![finding(json!({}))]),
                    &review,
                    |side, _path: String| async move {
                        (side == Side::Additions).then(|| FILE.to_string())
                    },
                )
                .await
            }
        };
        let (drafts, dropped) = with(vec![posted(4, 4, false)]).await;
        assert_eq!(drafts, []);
        assert_eq!(
            dropped[0].reason,
            "the pull request already has a comment on that line"
        );
        // A thread over lines 3 to 5 is on line 4 too.
        assert_eq!(with(vec![posted(3, 5, false)]).await.0, []);
        // Another line's thread, or one on lines that are gone, leaves it.
        assert_eq!(with(vec![posted(3, 3, false)]).await.0.len(), 1);
        assert_eq!(with(vec![posted(4, 4, true)]).await.0.len(), 1);
    }

    #[tokio::test]
    async fn a_removed_line_of_a_renamed_file_is_read_under_its_old_path() {
        let patch = PATCH.replace("a/src/pay.ts", "a/src/old.ts");
        let g = guidelines();
        let review = Review {
            patch: &patch,
            guidelines: &g,
            existing: &[],
            posted: &[],
            files: &[],
            nits: true,
            most: MAX_FINDINGS,
            root: Path::new("/nowhere"),
            merge_base: "main",
        };
        let left = finding(json!({ "side": "LEFT", "anchor_text": "  return amount;" }));
        let (drafts, dropped) = check(
            &found(vec![left]),
            &review,
            |side, path: String| async move {
                (side == Side::Deletions && path == "src/old.ts")
                    .then(|| FILE.replace(" * 100", ""))
            },
        )
        .await;
        assert_eq!(dropped, []);
        assert_eq!(
            (drafts[0].path.as_str(), drafts[0].side, drafts[0].end),
            ("src/pay.ts", Side::Deletions, 4)
        );
    }

    #[tokio::test]
    async fn a_start_before_the_hunk_moves_to_its_first_line() {
        let (drafts, _) = run(vec![finding(json!({ "start_line": 1 }))], &[]).await;
        assert_eq!((drafts[0].start, drafts[0].end), (3, 4));
        assert_eq!(drafts[0].anchor.len(), 2);
    }

    #[tokio::test]
    async fn findings_that_dont_hold_are_dropped_with_a_reason() {
        let (drafts, dropped) = run(
            vec![
                finding(json!({ "anchor_text": "return total;" })),
                finding(json!({ "line": 1, "start_line": 1, "anchor_text": "import x from 'y';" })),
                finding(json!({ "path": "src/other.ts" })),
                finding(json!({ "guideline": { "file": "AGENTS.md", "quote": "Money is a float in dollars." } })),
            ],
            &[],
        )
        .await;
        assert_eq!(drafts, []);
        let reasons: Vec<&str> = dropped.iter().map(|d| d.reason.as_str()).collect();
        assert_eq!(
            reasons,
            [
                "its line doesn't match the file",
                "outside the lines this pull request changes",
                "not a file in this diff",
                "the guideline it quotes doesn't say that, or doesn't apply here",
            ]
        );
        assert_eq!(
            dropped[0].body,
            "src/pay.ts:4 Callers already pass cents, so this charges 100×."
        );
    }

    #[tokio::test]
    async fn a_correctly_quoted_guideline_is_kept_and_a_plausible_finding_becomes_a_question() {
        let (drafts, _) = run(
            vec![finding(json!({
                "verdict": "PLAUSIBLE",
                "guideline": { "file": "AGENTS.md", "quote": "Money is an integer number of cents." },
            }))],
            &[],
        )
        .await;
        assert!(drafts[0].body.starts_with("question: "));
        assert_eq!(
            drafts[0]
                .proposal
                .as_ref()
                .unwrap()
                .guideline
                .as_ref()
                .unwrap()
                .file,
            "AGENTS.md"
        );
    }

    #[tokio::test]
    async fn at_most_5_important_first_at_most_2_nits() {
        use Severity::{Important, Nit};
        let nit = finding(json!({ "severity": "nit", "label": "nitpick", "blocking": false }));
        let many = [vec![nit; 4], vec![finding(json!({})); 4]].concat();
        let (drafts, dropped) = run(many, &[]).await;
        let severities: Vec<Severity> = drafts
            .iter()
            .map(|d| d.proposal.as_ref().unwrap().severity)
            .collect();
        assert_eq!(
            severities,
            [Important, Important, Important, Important, Nit]
        );
        assert_eq!(dropped.len(), 3);
        assert_eq!(dropped[0].reason, "over the limit of 5 (2 nits)");
    }

    #[tokio::test]
    async fn a_line_another_reviewer_has_a_comment_on_is_said_once() {
        let first = finding(json!({}));
        let again = finding(json!({ "verdict": "PLAUSIBLE", "body": "Maybe." }));
        let answers = vec![
            typed(json!({ "findings": [first.clone(), first] })),
            typed(json!({ "findings": [again] })),
        ];
        let (drafts, dropped) = run_merged(&merged(answers), &[]).await;
        let verdicts: Vec<Verdict> = drafts
            .iter()
            .map(|d| d.proposal.as_ref().unwrap().verdict)
            .collect();
        assert_eq!(verdicts, [Verdict::Confirmed, Verdict::Confirmed]);
        assert_eq!(dropped.len(), 1);
        assert_eq!(
            dropped[0].reason,
            "another reviewer has a comment on that line"
        );
    }

    #[tokio::test]
    async fn a_confirmed_finding_ranks_before_a_plausible_one_of_the_same_severity() {
        let plausible = finding(json!({ "verdict": "PLAUSIBLE", "body": "Maybe." }));
        let (drafts, _) = run(vec![plausible, finding(json!({}))], &[]).await;
        let verdicts: Vec<Verdict> = drafts
            .iter()
            .map(|d| d.proposal.as_ref().unwrap().verdict)
            .collect();
        assert_eq!(verdicts, [Verdict::Confirmed, Verdict::Plausible]);
    }

    #[tokio::test]
    async fn evidence_keeps_path_line_only_and_a_bare_name_resolves_to_its_one_repo_path() {
        let files: Vec<String> = ["src/pay.ts", "src/checkout.ts", "a/util.ts", "b/util.ts"]
            .map(str::to_string)
            .to_vec();
        let evidence = json!({ "evidence": ["checkout.ts:12-14: calls pay(cents)", "src/pay.ts:4", "util.ts:3", "no location here"] });
        let (drafts, _) = run(vec![finding(evidence)], &files).await;
        assert_eq!(
            drafts[0].proposal.as_ref().unwrap().evidence,
            ["src/checkout.ts:12-14", "src/pay.ts:4"]
        );
    }

    #[tokio::test]
    async fn a_scanners_finding_a_proposal_names_matters_and_one_it_cleared_doesnt() {
        let files = vec!["src/pay.ts".to_owned(), "src/checkout.ts".to_owned()];
        let (drafts, _) = run(
            vec![finding(json!({"body": "renderEmail passes the user's name to _.template, so CVE-2021-23337 reaches it."}))],
            &files,
        )
        .await;
        let out = json!({"cleared": [
            {"path": "yarn.lock", "line": 5, "concern": "GHSA-x semver ReDoS", "why": "semver only parses our own versions", "evidence": []},
            {"path": "config/dev.env", "line": 3, "concern": "aws-access-key-id", "why": "It's AWS's documented example key; nothing reads dev.env.", "evidence": []},
            {"path": "Dockerfile", "line": 1, "concern": "runs as root (DS-0002)", "why": "elsewhere", "evidence": []},
            {"path": "Dockerfile", "line": 1, "concern": "DS-0002", "why": "The image is only for local tests.", "evidence": []},
        ]});
        let verdicts = security_verdicts(
            &typed(out),
            &drafts,
            &[
                scanned("package-lock.json", "CVE-2021-23337"),
                scanned("package-lock.json", "CVE-2021-23337"),
                scanned("config/dev.env", "aws-access-key-id"),
                scanned("Dockerfile", "DS-0002"),
                scanned("package.json", "CVE-2020-28500"),
            ],
        );
        let said: Vec<(&str, bool, &str)> = verdicts
            .iter()
            .map(|v| (v.rule.as_str(), v.matters, v.why.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("CVE-2021-23337", true, "renderEmail passes the user's name to _.template, so CVE-2021-23337 reaches it."),
                ("aws-access-key-id", false, "It's AWS's documented example key; nothing reads dev.env."),
                ("DS-0002", false, "elsewhere"),
            ],
            "once each; one it said nothing of has no verdict"
        );
    }

    #[test]
    fn a_finding_cleared_at_its_own_path_takes_that_reason() {
        let out = json!({"cleared": [
            {"path": "a/package-lock.json", "line": 2, "concern": "CVE-1", "why": "not here", "evidence": []},
            {"path": "b/package-lock.json", "line": 2, "concern": "CVE-1", "why": "b never calls it", "evidence": []},
        ]});
        let verdicts =
            security_verdicts(&typed(out), &[], &[scanned("b/package-lock.json", "CVE-1")]);
        assert_eq!(verdicts[0].why, "b never calls it");
    }

    #[test]
    fn each_scanners_finding_gets_its_own_verdict_by_scanner_path_and_rule() {
        let out = json!({"cleared": [
            {"path": "package-lock.json", "line": 2, "concern": "CVE-1", "why": "only the build calls it", "evidence": []},
        ]});
        let verdicts = security_verdicts(
            &typed(out),
            &[],
            &[
                found_by("trivy", "package-lock.json", "CVE-1"),
                found_by("dependabot", "package-lock.json", "CVE-1"),
                found_by("trivy", "package-lock.json", "CVE-1"),
                found_by("gitleaks", "a.env", "generic-api-key"),
            ],
        );
        let said: Vec<(&str, &str, &str, bool)> = verdicts
            .iter()
            .map(|v| {
                (
                    v.scanner.as_str(),
                    v.path.as_str(),
                    v.rule.as_str(),
                    v.matters,
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("trivy", "package-lock.json", "CVE-1", false),
                ("dependabot", "package-lock.json", "CVE-1", false),
            ],
            "once per scanner; one it said nothing of has none"
        );
    }

    #[test]
    fn only_findings_it_was_shown_are_resolved() {
        let d = |id: &str| Draft {
            id: id.into(),
            ..Draft::written(place("a.ts", 1), String::new())
        };
        let earlier = [d("p1"), d("p2")];
        let answer = json!({"resolved": ["p2", "someone-else", "p2"]});
        let ids: Vec<&str> = resolved_by(&typed(answer), &earlier)
            .iter()
            .map(|d| d.id.as_str())
            .collect();
        assert_eq!(ids, ["p2"]);
        assert_eq!(resolved_by(&Findings::default(), &earlier).len(), 0);
    }

    #[tokio::test]
    async fn an_anchor_copied_escaped_from_the_prompt_still_matches() {
        let g = guidelines();
        let review = Review {
            patch: PATCH,
            guidelines: &g,
            existing: &[],
            posted: &[],
            files: &[],
            nits: true,
            most: MAX_FINDINGS,
            root: Path::new("/nowhere"),
            merge_base: "main",
        };
        let escaped = finding(json!({ "anchor_text": "  return a &lt; b &amp;&amp; c;" }));
        let (drafts, dropped) = check(&found(vec![escaped]), &review, |_, _| async {
            Some(FILE.replace("amount * 100", "a < b && c"))
        })
        .await;
        assert_eq!(dropped, []);
        assert_eq!(drafts[0].anchor, ["  return a < b && c;"]);
    }

    #[test]
    fn what_a_review_leaves_unchecked_or_unread_is_open_and_nothing_else_is() {
        let files: Vec<String> = ["src/panel.tsx", "src/types.ts", "gen/types.ts"]
            .map(String::from)
            .into();
        let categories = BTreeMap::from([("gen/types.ts".to_owned(), FileCategory::Generated)]);
        let answer = typed(json!({
            "covered": [{"path": "src/panel.tsx", "note": "the part"}],
            "unchecked": [
                {"path": "src/types.ts", "what": "I didn't read the derived type."},
                {"path": null, "what": "  "},
            ],
        }));
        assert_eq!(
            open(&answer, &files, &categories),
            ["`src/types.ts`: I didn't read the derived type."]
        );
        let unread = typed(json!({"covered": [{"path": "src/panel.tsx", "note": "n"}]}));
        assert_eq!(
            open(&unread, &files, &categories),
            ["`src/types.ts`: changed, and your report doesn't say you read it."]
        );
        let done = typed(
            json!({"covered": [{"path": "src/panel.tsx", "note": "n"}, {"path": "src/types.ts", "note": "n"}]}),
        );
        assert_eq!(open(&done, &files, &categories), Vec::<String>::new());
        let turn = closing_turn(&open(&answer, &files, &categories));
        assert!(
            turn.contains("- `src/types.ts`: I didn't read the derived type.\n"),
            "{turn}"
        );
    }

    #[test]
    fn a_closing_turn_adds_to_the_report_and_says_what_is_still_open() {
        let before = typed(json!({
            "findings": [at("a.ts", 3, "first")],
            "summary": "Small.",
            "covered": [{"path": "a.ts", "note": "n"}],
            "traced": [],
            "cleared": [],
            "unchecked": [{"path": "b.ts", "what": "didn't read b"}, {"path": null, "what": "CI"}],
            "resolved": [],
            "structure": {"said": "One guard.", "notes": []},
        }));
        let after = typed(json!({
            "findings": [at("a.ts", 3, "first, said again"), at("b.ts", 9, "new")],
            "summary": "Ignored.",
            "covered": [{"path": "b.ts", "note": "read b"}],
            "traced": [{"what": "CI: 24 passed, 9 skipped", "evidence": ["b.ts:1"]}],
            "cleared": [],
            "unchecked": [{"path": null, "what": "Deploy is still running"}],
            "resolved": [],
            "structure": {"said": "Ignored.", "notes": [{"path": "b.ts", "line": 9, "note": "n"}]},
        }));
        let out = closed(before, after);
        let bodies: Vec<&str> = out.findings.iter().map(|f| f.body.as_str()).collect();
        assert_eq!(bodies, ["first", "new"]);
        assert_eq!(out.covered.len(), 2);
        assert_eq!(out.traced[0].what, "CI: 24 passed, 9 skipped");
        assert_eq!(
            out.unchecked,
            [Unchecked {
                path: None,
                what: "Deploy is still running".into()
            }]
        );
        assert_eq!(out.summary, "Small.");
        assert_eq!(out.structure.said, "One guard.");
        assert_eq!(out.structure.notes.len(), 1);
    }
}
