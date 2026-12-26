//! What a change can break: the declarations it changes that code it doesn't touch uses, by the
//! kind of change, and a new migration dated before the base's newest.

use std::fmt::Write;

use serde_json::Value;

use super::defs::Detail;
use super::text::{places, SHAPE};
use super::Engine;

/// The dated files the change adds that sort before the base's newest in their folder: each
/// with the newest's name, and the base. A migration dated before main's newest runs out of
/// order, or never.
pub(super) async fn out_of_order(
    engine: &(impl Engine + ?Sized),
) -> (String, Vec<(String, String)>) {
    use nit_code::patch::{parse, Kind};
    let added: Vec<String> = parse(&engine.patch().await)
        .into_iter()
        .filter(|f| f.kind == Kind::New)
        .map(|f| f.name)
        .collect();
    let (_, base) = engine.scope();
    let found = nit_repo::git::backdated(engine.root(), &base, &added)
        .await
        .into_iter()
        .map(|(path, newest)| {
            let newest = newest.rsplit('/').next().unwrap_or(&newest).to_owned();
            (path, newest)
        })
        .collect();
    (base, found)
}

/// [`out_of_order`] as `impact` says it, first.
pub(super) async fn backdated(engine: &(impl Engine + ?Sized)) -> String {
    let (base, found) = out_of_order(engine).await;
    let mut out = String::new();
    for (path, newest) in found {
        let _ = writeln!(
            out,
            "Dated before {base}'s newest: {path} sorts before {newest}, so what runs the folder in name order (migrations) runs it out of order, or never where {newest} already ran. Give it a later date.\n"
        );
    }
    out
}

/// The declarations whose uses an impact lists; the rest are a `references` call away.
const RADIUS_DETAIL: usize = 5;

/// The refactors the change left unfinished: a call it replaced in several places that code it
/// didn't touch still makes.
fn old_forms(impact: &Value) -> String {
    let mut out = String::new();
    for f in impact["oldForms"].as_array().into_iter().flatten() {
        let (old, new) = (
            f["old"].as_str().unwrap_or("?"),
            f["new"].as_str().unwrap_or("?"),
        );
        let _ = writeln!(
            out,
            "\nStill the old form: the change replaced {old}( with {new}( in {} places; {} {} it doesn't touch still call {old}(:",
            f["replaced"],
            f["left"],
            if f["left"] == 1 { "line" } else { "lines" },
        );
        out.push_str(&places(&f["places"]));
    }
    out
}

/// What changed that nothing else uses: still changed, for a reviewer to read.
fn quiet(impact: &Value) -> String {
    let quiet: Vec<String> = impact["quiet"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            let gone = if q["removed"] == true {
                ", removed"
            } else {
                ""
            };
            format!(
                "{} ({}:{}{gone})",
                q["name"].as_str().unwrap_or("?"),
                q["path"].as_str().unwrap_or("?"),
                q["line"]
            )
        })
        .collect();
    if quiet.is_empty() {
        String::new()
    } else {
        format!(
            "\nAlso changed, used nowhere outside the change: {}\n",
            quiet.join(", ")
        )
    }
}

/// A change's impact: a table of the declarations (CSV, most used first), then the uses of the
/// first few.
pub(super) fn radius(impact: &Value) -> String {
    let symbols = impact["symbols"].as_array().map_or(&[][..], Vec::as_slice);
    let quiet = quiet(impact);
    let old = old_forms(impact);
    if symbols.is_empty() {
        return format!(
            "Nothing outside this change uses a declaration it changes or removes.\n{quiet}{old}"
        );
    }
    // Removed and exact rows first, then a SQL function's by its name's text, then rows only
    // matched by name; a row twice (two declarations of one name with the same uses) once.
    let rank = |s: &Value| match (
        s["removed"] == true,
        s["ambiguous"] == true,
        s["byString"] == true,
    ) {
        (true, ..) => 0,
        (_, false, false) => 1,
        (_, false, true) => 2,
        (_, true, _) => 3,
    };
    let mut seen = std::collections::HashSet::new();
    let mut symbols: Vec<&Value> = symbols
        .iter()
        .filter(|s| {
            seen.insert((
                s["name"].to_string(),
                s["uses"].to_string(),
                s["ambiguous"] == true,
            ))
        })
        .collect();
    symbols.sort_by_key(|s| rank(s));
    let mut out = String::from("name,at,uses,files,change,note\n");
    for symbol in &symbols {
        let text = |key: &str| symbol[key].as_str().unwrap_or("?");
        let change = changes(symbol).join(" ");
        let note = [
            ("removed", symbol["removed"] == true),
            ("by-name", symbol["ambiguous"] == true),
            ("by-string", symbol["byString"] == true),
            (
                "exact",
                symbol["exact"] == true && symbol["ambiguous"] != true,
            ),
        ]
        .iter()
        .filter(|(_, on)| *on)
        .map(|(note, _)| *note)
        .collect::<Vec<_>>()
        .join(" ");
        let _ = writeln!(
            out,
            "{},{}:{},{},{},{change},{note}",
            text("name"),
            text("path"),
            symbol["line"],
            symbol["uses"],
            symbol["files"]
        );
    }
    if impact["truncated"] == true {
        out.push_str("(the change touches more declarations than nit asked about)\n");
    }
    let shown = match SHAPE.try_with(|s| s.detail).unwrap_or_default() {
        Detail::Concise => RADIUS_DETAIL,
        Detail::Detailed => symbols.len(),
    };
    for symbol in symbols.iter().take(shown) {
        out.push_str(&reach(symbol));
    }
    if symbols.len() > shown {
        out.push_str("\n(the others' uses: symbol, or impact with detail detailed)\n");
    }
    out.push_str(&quiet);
    out.push_str(&old);
    out.push_str("\nNext: read a call site with read (path:line); symbol with show callers for exact callers; diff for what changed in a file.\n");
    out
}

/// Past this many uses, a row matched only by name lists none: they'd read as callers.
const MOST_BY_NAME: u64 = 50;
/// Past this many lines, a changed string's readers are one line: it's a common word.
const MOST_TEXT_READERS: u64 = 20;

/// An impact row's kinds of change: `signature`, `throws`, `returns`, `literal`, `body`.
fn changes(symbol: &Value) -> Vec<&str> {
    symbol["change"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// What one changed declaration can break, by the kind of change: its uses for a signature or
/// return, what reads its changed thrown value or string, a line for a change inside its body.
fn reach(symbol: &Value) -> String {
    let name = symbol["name"].as_str().unwrap_or("?");
    let change = changes(symbol);
    let mut out = String::new();
    let uses = symbol["uses"].as_u64().unwrap_or(0);
    if symbol["ambiguous"] == true && uses > MOST_BY_NAME {
        // Many uses of a name others share: listing some would read as callers.
        let _ = writeln!(
            out,
            "\n{name}: {uses} uses by name, not resolved; symbol {{\"name\": \"{name}\", \"at\": \"{}:{}\", \"show\": [\"callers\"]}}",
            symbol["path"].as_str().unwrap_or("?"),
            symbol["line"]
        );
    } else if symbol["places"].as_array().is_some_and(|p| !p.is_empty()) {
        let _ = writeln!(out, "\n{name}:");
        out.push_str(&places(&symbol["places"]));
    }
    let readers = symbol["readers"].as_array().map_or(&[][..], Vec::as_slice);
    if !readers.is_empty() {
        let _ = writeln!(
            out,
            "\n{name} changed what it throws, returns or writes ({}): what reads it, not its {} uses, is what can break:",
            change.join(", "),
            symbol["uses"]
        );
        for r in readers {
            let what = r["what"].as_str().unwrap_or("?");
            let lines = r["uses"].as_u64().unwrap_or(0);
            // A string on hundreds of lines is a common word, not this value's readers.
            if what.starts_with('"') && lines > MOST_TEXT_READERS {
                let _ = writeln!(
                    out,
                    "{what}: {lines} lines, too common to be this change's readers"
                );
                continue;
            }
            let _ = writeln!(
                out,
                "{what} ({lines} line{}):",
                if lines == 1 { "" } else { "s" }
            );
            out.push_str(&places(&r["places"]));
        }
    } else if change.iter().any(|k| matches!(*k, "throws" | "literal"))
        && !change.contains(&"signature")
    {
        let _ = writeln!(
            out,
            "\n{name} changed what it throws or writes, and no line outside the change reads its status, message, class or content type."
        );
    }
    if change == ["body"] {
        let _ = writeln!(
            out,
            "\n{name} changed only inside its body (not its signature, a thrown or returned value, or a string): its {} uses are counted, not listed. symbol with show callers lists them if what it computes changed.",
            symbol["uses"]
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The answer for a changed thrown value is what reads it; for a body change, a line.
    #[test]
    fn impact_says_what_reads_a_changed_thrown_value_and_a_line_for_a_body_change() {
        let thrown = json!({"name": "requirePermissions", "uses": 252, "change": ["throws"], "places": [],
            "readers": [{"what": "status 429", "uses": 1, "places": [{"path": "docs/openapi.yaml", "line": 6, "text": "\"429\":"}]}]});
        assert_eq!(
            reach(&thrown),
            "\nrequirePermissions changed what it throws, returns or writes (throws): what reads it, not its 252 uses, is what can break:\nstatus 429 (1 line):\ndocs/openapi.yaml:6  \"429\":\n"
        );
        let body =
            json!({"name": "total", "uses": 2, "change": ["body"], "places": [], "readers": []});
        assert!(
            reach(&body).contains("total changed only inside its body"),
            "{}",
            reach(&body)
        );
    }
}
