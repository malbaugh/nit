//! What a co-review covered, traced and cleared, and the changed tests it leaves without one.

use std::collections::BTreeMap;

use nit_app::types::{
    Cleared, CoReview, Covered, FileCategory, Structure, StructureNote, Traced, Unchecked,
};
use nit_code::patch::{hunk_ranges, Hunks};

use super::findings::location;
use super::prompt::ANGLES;
use super::set_aside;
use crate::schema::Findings;

/// The most of each part of an account that is kept, and the most one line of it says.
const MAX_ACCOUNT: usize = 12;

const MAX_NOTE: usize = 240;

/// One line of an account as it is kept: trimmed, on one line, within [`MAX_NOTE`] characters.
pub(super) fn note(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_NOTE) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// The locations among `evidence` that name a tracked file, each once.
fn locations(evidence: &[String], files: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in evidence.iter().filter_map(|e| location(e, files)) {
        let tracked = e
            .rsplit_once(':')
            .is_some_and(|(path, _)| files.iter().any(|f| f == path));
        if tracked && !out.contains(&e) {
            out.push(e);
        }
    }
    out.truncate(6);
    out
}

/// The agent's account of its review (the `covered`, `traced`, `cleared` and `unchecked` of its
/// answer), with what doesn't hold dropped as findings are: a file it says it read must be in the
/// diff, a trace must name a place in a tracked file, and a line it cleared must be one the
/// change touches (else the line is forgotten and the file kept). `unread` is nit's own: the
/// changed code the account doesn't cover, which `categories` says isn't generated or docs.
#[must_use]
pub fn account(
    answer: &Findings,
    patch: &str,
    files: &[String],
    categories: &BTreeMap<String, FileCategory>,
    parts: usize,
) -> CoReview {
    // Each part's reviewers account for its files, each from its angle, the rules' included.
    let most = MAX_ACCOUNT * parts.max(1) * (ANGLES.len() + 1);
    let ranges = hunk_ranges(patch);
    let hunks = |path: &str| ranges.iter().find(|(p, _)| p == path).map(|(_, h)| h);
    let known = |path: &str| hunks(path).is_some() || files.iter().any(|f| f == path);

    let mut covered: Vec<Covered> = Vec::new();
    for c in &answer.covered {
        if hunks(&c.path).is_some() && !covered.iter().any(|k| k.path == c.path) {
            covered.push(Covered {
                path: c.path.clone(),
                note: note(&c.note),
            });
        }
    }
    let traced = answer
        .traced
        .iter()
        .map(|t| Traced {
            what: note(&t.what),
            evidence: locations(&t.evidence, files),
        })
        .filter(|t| !t.what.is_empty() && !t.evidence.is_empty())
        .take(most)
        .collect();
    let cleared = answer
        .cleared
        .iter()
        .filter_map(|c| {
            let file = hunks(&c.path)?;
            let line = c.line.filter(|&l| {
                let l = i64::from(l);
                file.new.iter().any(|&(a, b)| l >= a && l <= b)
            });
            Some(Cleared {
                line,
                concern: note(&c.concern),
                why: note(&c.why),
                evidence: locations(&c.evidence, files),
                path: c.path.clone(),
            })
        })
        .filter(|c| !c.concern.is_empty() && !c.why.is_empty())
        .take(most)
        .collect();
    let mut unchecked: Vec<Unchecked> = answer
        .unchecked
        .iter()
        .filter(|u| u.path.as_deref().is_none_or(known))
        .map(|u| Unchecked {
            path: u.path.clone(),
            what: note(&u.what),
        })
        .filter(|u| !u.what.is_empty())
        .take(most)
        .collect();
    if parts > 1 {
        unchecked.extend(set_aside_notes(&ranges, categories, parts));
    }
    let said_why = |path: &str| unchecked.iter().any(|u| u.path.as_deref() == Some(path));
    let unread = ranges
        .iter()
        .map(|(path, _)| path)
        .filter(|path| {
            set_aside(path, categories).is_none()
                && !covered.iter().any(|c| &c.path == *path)
                && !said_why(path)
        })
        .cloned()
        .collect();
    let structure = structure_of(&answer.structure, &known);
    let summary = note(&answer.summary);
    CoReview {
        files: ranges.len(),
        structure,
        summary: (!summary.is_empty()).then_some(summary),
        covered,
        traced,
        cleared,
        unchecked,
        unread,
        ..CoReview::default()
    }
}

/// What a review in parts left out ([`set_aside`]), said by kind.
fn set_aside_notes(
    ranges: &[(String, Hunks)],
    categories: &BTreeMap<String, FileCategory>,
    parts: usize,
) -> Vec<Unchecked> {
    let mut aside: BTreeMap<&str, usize> = BTreeMap::new();
    for (path, _) in ranges {
        if let Some(why) = set_aside(path, categories) {
            *aside.entry(why).or_default() += 1;
        }
    }
    aside
        .into_iter()
        .map(|(why, n)| Unchecked {
            path: None,
            what: format!("{n} {why} files set aside: the change was reviewed in {parts} parts, and they were in none."),
        })
        .collect()
}

/// What the review thought of how the change is built, its notes kept to files it knows.
fn structure_of(said: &Structure, known: &dyn Fn(&str) -> bool) -> Structure {
    Structure {
        said: note(&said.said),
        notes: said
            .notes
            .iter()
            .filter(|n| n.path.as_deref().is_none_or(known))
            .map(|n| StructureNote {
                note: note(&n.note),
                ..n.clone()
            })
            .filter(|n| !n.note.is_empty())
            .take(MAX_ACCOUNT)
            .collect(),
    }
}

/// A declaration the change alters, as the test check reads it: where it is, and the files of
/// the tests that use it, in this change and outside it.
pub struct Tested {
    pub path: String,
    pub name: String,
    pub line: u32,
    /// Test files this change touches that use it.
    pub in_change: Vec<String>,
    /// Test files this change doesn't touch that use it.
    pub elsewhere: Vec<String>,
}

/// The most changed declarations the test check lists.
const MAX_GAPS: usize = 8;

/// Changed behaviour no test in this change touches, for the card's "Tests": the
/// declarations no test uses at all, and those whose tests the change left as they were. One line
/// a file for each, however many declarations it names: a line each reads as the same thing said
/// over and over.
#[must_use]
pub fn test_gaps(changed: &[Tested]) -> Vec<Unchecked> {
    let open: Vec<&Tested> = changed
        .iter()
        .filter(|t| t.in_change.is_empty())
        .take(MAX_GAPS)
        .collect();
    let together = |a: &Tested, b: &Tested| {
        a.path == b.path && a.elsewhere.is_empty() == b.elsewhere.is_empty()
    };
    let mut gaps = Vec::new();
    for (i, first) in open.iter().enumerate() {
        if open[..i].iter().any(|t| together(t, first)) {
            continue;
        }
        let group: Vec<&Tested> = open[i..]
            .iter()
            .copied()
            .filter(|t| together(t, first))
            .collect();
        let names = listed(
            &group
                .iter()
                .map(|t| format!("`{}` (line {})", t.name, t.line))
                .collect::<Vec<_>>(),
        );
        let it = if group.len() == 1 { "it" } else { "them" };
        let mut tests: Vec<&str> = Vec::new();
        for p in group.iter().flat_map(|t| &t.elsewhere) {
            let name = p.rsplit('/').next().unwrap_or(p);
            if !tests.contains(&name) {
                tests.push(name);
            }
        }
        gaps.push(Unchecked {
            path: Some(first.path.clone()),
            what: if tests.is_empty() {
                format!("{names} changed, and no test uses {it}.")
            } else {
                tests.truncate(3);
                format!(
                    "{names} changed; the tests that use {it} ({}) weren't touched, so they may not cover the new behaviour.",
                    tests.join(", ")
                )
            },
        });
    }
    gaps
}

/// "a", "a and b", "a, b and c".
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use nit_app::types::Covered;
    use serde_json::json;

    use super::*;
    use crate::coreview::tests::{typed, PATCH};
    use crate::schema::Findings;

    #[test]
    fn the_account_keeps_what_it_thought_of_the_structure() {
        let files = vec!["src/pay.ts".to_string()];
        let answer = json!({"structure": {
        "said": "  One guard, in the function both callers share. ",
        "notes": [
            {"path": "src/pay.ts", "line": 4, "note": "pay now does conversion and charging"},
            {"path": "src/ghost.ts", "line": null, "note": "not a file here"},
            {"path": null, "line": null, "note": " "},
        ]}});
        let report = account(&typed(answer), PATCH, &files, &BTreeMap::new(), 1);
        assert_eq!(
            report.structure.said,
            "One guard, in the function both callers share."
        );
        let notes: Vec<(Option<&str>, Option<u32>, &str)> = report
            .structure
            .notes
            .iter()
            .map(|n| (n.path.as_deref(), n.line, n.note.as_str()))
            .collect();
        assert_eq!(
            notes,
            [(
                Some("src/pay.ts"),
                Some(4),
                "pay now does conversion and charging"
            )]
        );
    }

    #[test]
    fn changed_code_no_test_in_the_change_touches_is_a_gap() {
        let t = |name: &str, in_change: &[&str], elsewhere: &[&str]| Tested {
            path: "src/pay.ts".into(),
            name: name.into(),
            line: 4,
            in_change: in_change.iter().map(|s| (*s).to_string()).collect(),
            elsewhere: elsewhere.iter().map(|s| (*s).to_string()).collect(),
        };
        let gaps = test_gaps(&[
            t("pay", &["src/pay.test.ts"], &[]),
            t("refund", &[], &[]),
            t("charge", &[], &["test/charge.test.ts"]),
        ]);
        let said: Vec<&str> = gaps.iter().map(|g| g.what.as_str()).collect();
        assert_eq!(
            said,
            [
                "`refund` (line 4) changed, and no test uses it.",
                "`charge` (line 4) changed; the tests that use it (charge.test.ts) weren't touched, so they may not cover the new behaviour."
            ]
        );
        // A file's declarations share a line: one for those with no test, one for the others.
        let mut elsewhere = t("total", &[], &[]);
        elsewhere.path = "src/sum.ts".into();
        let gaps = test_gaps(&[
            t("refund", &[], &[]),
            t("charge", &[], &["test/charge.test.ts"]),
            elsewhere,
            t("notify", &[], &[]),
            t("round", &[], &[]),
            t(
                "settle",
                &[],
                &["test/charge.test.ts", "test/settle.test.ts"],
            ),
        ]);
        let said: Vec<(&str, &str)> = gaps
            .iter()
            .map(|g| (g.path.as_deref().unwrap_or(""), g.what.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("src/pay.ts", "`refund` (line 4), `notify` (line 4) and `round` (line 4) changed, and no test uses them."),
                ("src/pay.ts", "`charge` (line 4) and `settle` (line 4) changed; the tests that use them (charge.test.ts, settle.test.ts) weren't touched, so they may not cover the new behaviour."),
                ("src/sum.ts", "`total` (line 4) changed, and no test uses it."),
            ]
        );
    }

    #[test]
    fn an_account_keeps_what_holds_and_names_the_code_it_left_unread() {
        let patch = format!(
            "{PATCH}diff --git a/src/tax.ts b/src/tax.ts\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/bun.lock b/bun.lock\n@@ -1 +1 @@\n-a\n+b\n"
        );
        let files: Vec<String> = ["src/pay.ts", "src/tax.ts", "src/checkout.ts", "bun.lock"]
            .map(str::to_string)
            .to_vec();
        let categories = [("bun.lock".to_string(), FileCategory::Generated)].into();
        let answer = json!({
            "summary": "  Low risk:\n one sign flip. ",
            "covered": [
                {"path": "src/pay.ts", "note": "the cents maths"},
                {"path": "src/pay.ts", "note": "again"},
                {"path": "src/ghost.ts", "note": "never in the diff"},
            ],
            "traced": [
                {"what": "followed pay's 2 callers", "evidence": ["checkout.ts:12", "nowhere.ts:3"]},
                {"what": "read the docs", "evidence": ["somewhere"]},
            ],
            "cleared": [
                {"path": "src/pay.ts", "line": 4, "concern": "overflow", "why": "amounts are capped", "evidence": ["src/checkout.ts:9"]},
                {"path": "src/pay.ts", "line": 90, "concern": "rounding", "why": "integers only", "evidence": []},
                {"path": "src/ghost.ts", "line": 1, "concern": "x", "why": "y", "evidence": []},
            ],
            "unchecked": [
                {"path": "src/checkout.ts", "what": "no test calls pay with a refund"},
                {"path": null, "what": "the production config"},
                {"path": "src/ghost.ts", "what": "made up"},
            ],
        });
        let report = account(&typed(answer), &patch, &files, &categories, 1);
        assert_eq!(report.files, 3);
        assert_eq!(report.summary.as_deref(), Some("Low risk: one sign flip."));
        assert_eq!(
            report.covered,
            [Covered {
                path: "src/pay.ts".into(),
                note: "the cents maths".into()
            }]
        );
        assert_eq!(
            report.traced.len(),
            1,
            "a trace with no place it read is dropped"
        );
        assert_eq!(report.traced[0].evidence, ["src/checkout.ts:12"]);
        let lines: Vec<Option<u32>> = report.cleared.iter().map(|c| c.line).collect();
        assert_eq!(
            lines,
            [Some(4), None],
            "a line outside the change is forgotten"
        );
        let unchecked: Vec<Option<&str>> =
            report.unchecked.iter().map(|u| u.path.as_deref()).collect();
        assert_eq!(unchecked, [Some("src/checkout.ts"), None]);
        assert_eq!(report.unread, ["src/tax.ts"], "the lockfile doesn't count");
    }

    #[test]
    fn an_answer_with_no_account_is_an_empty_one() {
        let report = account(&Findings::default(), PATCH, &[], &BTreeMap::new(), 1);
        assert_eq!(report.covered, []);
        assert_eq!(report.unread, ["src/pay.ts"]);
        assert_eq!(report.summary, None);
    }
}
