//! The review's first turn: what nit itself found in the change for the agent to check, what it
//! can break, and the change itself when it is small.

use std::fmt::{self, Write};
use std::sync::Arc;

use serde_json::Value;

use super::checks::{checks, introduced, security_item};
use super::diff::{changed_lines, has_extension};
use super::impact::{out_of_order, radius};
use super::text::{capped, MOST};
use super::{Engine, Question};

/// The name nit mcp asks for the first turn's findings by: not a listed tool.
pub const FIRST_TURN: &str = "nit_first_turn";

/// The most changed lines of a restated SQL function's difference shown in the first turn.
const MOST_RESTATED_INLINE: usize = 40;
/// A change this small is shown whole in the first turn.
const MOST_WHOLE_CHANGE: usize = 6_000;

/// The first turn: what nit found and what the change can break, and the change itself when it
/// is small. Written whole, it is what `review` answers after the review it chose.
pub struct FirstTurn {
    pub found: String,
    pub change: Option<String>,
}

impl fmt::Display for FirstTurn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.found.trim_end())?;
        if let Some(change) = &self.change {
            write!(f, "\n\n== The change\n{}", change.trim_end())?;
        }
        Ok(())
    }
}

/// What nit itself found in the change, for the agent to check and report: migrations out of
/// order, restated SQL functions with their difference, specs that declare a value it alters,
/// failed CI. Then what it can break; empty parts are left out.
pub async fn brief(engine: &Arc<dyn Engine>) -> FirstTurn {
    let patch = engine.patch().await;
    let files = nit_code::patch::parse(&patch);
    let (base, backdated) = out_of_order(engine.as_ref()).await;
    let mut items: Vec<String> = Vec::new();
    for (path, newest) in backdated {
        items.push(format!(
            "Migration out of order: {path} is dated before {base}'s newest, {newest}. A database that already ran the newer one runs this one out of order, or never. Fix: a later date."
        ));
    }
    for f in files.iter().filter(|f| has_extension(&f.name, "sql")) {
        let asked = Question::Restated {
            path: f.name.clone(),
        };
        let Ok(restated) = Arc::clone(engine).intel(asked).await else {
            continue;
        };
        items.extend(restated_items(&f.name, &restated));
    }
    let changed = nit_code::patch::changed_paths(&patch);
    let (impact, github, local, guidelines, every, security) = tokio::join!(
        Arc::clone(engine).intel(Question::Impact),
        engine.github(),
        engine.introduced(),
        crate::guidelines::load_guidelines(engine.root(), &base, &changed),
        crate::guidelines::every_guideline(engine.root(), &base),
        Arc::clone(engine).security()
    );
    let files = crate::guidelines::rules_for_files(&guidelines);
    if !files.is_empty() {
        items.push(format!(
            "Rules for these files, as {base} has them (read {{\"at\": \"path\"}}): check the change against them.\n   {}",
            files.join("\n   ")
        ));
    }
    let named = crate::guidelines::rules_naming(&every, &patch);
    if !named.is_empty() {
        items.push(format!(
            "Rules that name what this change adds: check each added line against its rule.\n   {}",
            named.join("\n   ")
        ));
    }
    let impact = impact.unwrap_or_default();
    items.extend(contract_items(&impact));
    for c in github["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["state"] == "failure")
    {
        items.push(format!(
            "CI failed: {}{}. checks has the lines it flags.",
            c["name"].as_str().unwrap_or("?"),
            c["summary"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map_or_default(|s| format!(" ({s})"))
        ));
    }
    items.extend(security_item(security.as_ref()));
    let mut out = String::new();
    if !items.is_empty() {
        out.push_str("== Check and report these (nit found them; each is a claim to verify)\n");
        for (i, item) in items.iter().enumerate() {
            let _ = writeln!(out, "{}. {item}", i + 1);
        }
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "== What it can break (impact)\n{}",
        radius(&impact).trim_end()
    );
    // CI only where there is some: a pull request's checks, or errors the change introduces.
    let errors = local["errors"].as_array().is_some_and(|e| !e.is_empty());
    if github["status"] == "ready" {
        let _ = writeln!(
            out,
            "\n== CI (checks)\n{}",
            (checks(&github) + &introduced(&github, &local)).trim_end()
        );
    } else if errors {
        let _ = writeln!(out, "{}", introduced(&github, &local).trim_end());
    }
    FirstTurn {
        found: capped(
            &out,
            MOST,
            "impact {} has what it can break whole, narrowed with scope or kinds; diff {} has the change",
        ),
        change: (patch.len() <= MOST_WHOLE_CHANGE && !patch.trim().is_empty())
            .then(|| patch.to_string()),
    }
}

/// A migration's restated SQL functions as first-turn items: the difference inline when short.
fn restated_items(path: &str, restated: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for r in restated.as_array().into_iter().flatten() {
        let (name, line) = (r["name"].as_str().unwrap_or("?"), &r["line"]);
        let Some(earlier) = r["earlier"].as_object() else {
            continue;
        };
        let diff = r["diff"].as_str().unwrap_or_default();
        if diff.is_empty() {
            continue;
        }
        let at = format!(
            "{}:{}",
            earlier["path"].as_str().unwrap_or("?"),
            earlier["line"]
        );
        let (added, removed) = changed_lines(diff);
        let changed = added + removed;
        if r["overridden"] == true {
            // Said first: where the later one ran, this definition never takes effect.
            out.push(format!(
                "Overridden SQL: {name} ({path}:{line}) is overridden by {at}, dated after this file, so this definition does not take effect where that one ran. diff {{\"at\": \"{path}\"}} has their {changed} differing lines: check what this one drops."
            ));
        } else if changed <= MOST_RESTATED_INLINE && r["cut"].as_u64().unwrap_or(0) == 0 {
            out.push(format!(
                "Restated SQL: {name} ({path}:{line}) restates {at}; the rest is a copy. Its only difference (old line numbers -, new +):\n{}\n   Review this hunk, and say in the review what it changes.",
                diff.trim_end()
            ));
        } else {
            out.push(format!(
                "Restated SQL: {name} ({path}:{line}) restates {at} with {changed} changed lines: diff {{\"at\": \"{path}\"}} has them."
            ));
        }
    }
    out
}

/// The spec lines among impact's readers: where a status, content type or message the change
/// alters is declared (an `OpenAPI` or JSON spec, or a status written as a key in code).
fn contract_items(impact: &Value) -> Vec<String> {
    static DECLARES: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#"^\s*["']?[1-5]\d\d["']?\s*:"#).ok());
    let mut out = Vec::new();
    for symbol in impact["symbols"].as_array().into_iter().flatten() {
        for r in symbol["readers"].as_array().into_iter().flatten() {
            // A status or a content type is a contract; a message or a class is only read.
            let what = r["what"].as_str().unwrap_or_default();
            if !(what.starts_with("status ") || (!what.starts_with('"') && what.contains('/'))) {
                continue;
            }
            for p in r["places"].as_array().into_iter().flatten() {
                let path = p["path"].as_str().unwrap_or_default();
                let text = p["text"].as_str().unwrap_or_default();
                let spec = [".yaml", ".yml", ".json"].iter().any(|e| path.ends_with(e))
                    || DECLARES.as_ref().is_some_and(|d| d.is_match(text));
                if spec {
                    out.push(format!(
                        "Contract: {path}:{} declares {} that {} changes: `{}`. Read it and check it still says what the change does.",
                        p["line"],
                        r["what"].as_str().unwrap_or("?"),
                        symbol["name"].as_str().unwrap_or("?"),
                        text.trim()
                    ));
                }
            }
        }
    }
    out.truncate(MOST_CONTRACT_ITEMS);
    out
}

/// The most spec lines the first turn names.
const MOST_CONTRACT_ITEMS: usize = 5;
