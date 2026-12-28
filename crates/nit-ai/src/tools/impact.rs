//! What a change can break: the declarations it changes that code it doesn't touch uses, by the
//! kind of change, and a new migration dated before the base's newest.

use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::defs::Detail;
use super::text::{places, typed, Place, Said, SHAPE};
use super::Engine;

/// What a change can break: `impact`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct Impact {
    /// New files dated before the base branch's newest in their folder: a migration that runs
    /// out of order, or never.
    pub backdated: Vec<Backdated>,
    /// The declarations the change alters that code outside it uses: removed and exact first,
    /// then by how many uses.
    pub symbols: Vec<Altered>,
    /// Declarations the change alters that nothing outside it uses.
    pub quiet: Vec<Quiet>,
    /// Calls the change replaced in several places that lines it didn't touch still make.
    pub old_forms: Vec<OldForm>,
    /// The change touches more declarations than nit asked about.
    pub truncated: bool,
}

/// A new file dated before the base branch's newest in its folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Backdated {
    pub path: String,
    /// The base branch's newest in the folder, by its name.
    pub newest: String,
    /// The base branch.
    pub base: String,
}

/// One declaration the change alters that lines outside the change use.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each says one thing about how its uses were found"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct Altered {
    pub name: String,
    /// "function", "class", "method"…
    pub kind: String,
    pub path: String,
    pub line: u64,
    /// It was there before the change and isn't now.
    pub removed: bool,
    /// Uses on lines the change doesn't touch, and the files they are in.
    pub uses: u64,
    pub files: u64,
    /// Another declaration has this name, and no import settled which: some uses may be its.
    pub ambiguous: bool,
    /// A language server found the uses, not their name.
    pub exact: bool,
    /// A SQL declaration's uses: lines of SQL and string literals that name it.
    pub by_string: bool,
    /// What changed: "signature", "returns", "throws", "literal", "body".
    pub change: Vec<String>,
    /// For a changed thrown value, return or string: what reads each value it altered.
    pub readers: Vec<Readers>,
    /// Its uses; none for a change only inside its body, which can't break them.
    pub places: Vec<Place>,
}

/// What reads one value a declaration's change altered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Readers {
    /// The value: "status 429", "\"Rate limit exceeded\"", "application/json", a class.
    pub what: String,
    /// How many lines read it.
    pub uses: u64,
    pub places: Vec<Place>,
}

/// A declaration the change alters that nothing outside it uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Quiet {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub line: u64,
    pub removed: bool,
}

/// A call the change replaced in several places, that lines it didn't touch still make.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct OldForm {
    /// The name called before, and after.
    pub old: String,
    pub new: String,
    /// How many places the change replaced it in, and how many lines it left calling it.
    pub replaced: u64,
    pub left: u64,
    pub places: Vec<Place>,
}

impl Impact {
    /// From nit's reading of the change's impact: removed and exact rows first, then a SQL
    /// function's by its name's text, then rows only matched by name; a row twice (two
    /// declarations of one name with the same uses) once.
    pub(super) fn of(found: &Value) -> Self {
        let mut impact: Self = typed(found);
        let rank = |s: &Altered| match (s.removed, s.ambiguous, s.by_string) {
            (true, ..) => 0,
            (_, false, false) => 1,
            (_, false, true) => 2,
            (_, true, _) => 3,
        };
        let mut seen = std::collections::HashSet::new();
        impact
            .symbols
            .retain(|s| seen.insert((s.name.clone(), s.uses, s.ambiguous)));
        impact.symbols.sort_by_key(rank);
        impact
    }

    /// The change's impact as `impact` says it: the migrations out of order, then the radius.
    pub(super) fn said(&self) -> Said {
        Said::new(self, backdated(&self.backdated) + &radius(self))
    }
}

/// The dated files the change adds that sort before the base's newest in their folder. A
/// migration dated before main's newest runs out of order, or never.
pub(super) async fn out_of_order(engine: &(impl Engine + ?Sized)) -> Vec<Backdated> {
    use nit_code::patch::{parse, Kind};
    let added: Vec<String> = parse(&engine.patch().await)
        .into_iter()
        .filter(|f| f.kind == Kind::New)
        .map(|f| f.name)
        .collect();
    let (_, base) = engine.scope();
    nit_repo::git::backdated(engine.root(), &base, &added)
        .await
        .into_iter()
        .map(|(path, newest)| Backdated {
            path,
            newest: newest.rsplit('/').next().unwrap_or(&newest).to_owned(),
            base: base.clone(),
        })
        .collect()
}

/// [`out_of_order`] as `impact` says it, first.
fn backdated(found: &[Backdated]) -> String {
    let mut out = String::new();
    for Backdated { path, newest, base } in found {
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
fn old_forms(impact: &Impact) -> String {
    let mut out = String::new();
    for f in &impact.old_forms {
        let _ = writeln!(
            out,
            "\nStill the old form: the change replaced {old}( with {new}( in {} places; {} {} it doesn't touch still call {old}(:",
            f.replaced,
            f.left,
            if f.left == 1 { "line" } else { "lines" },
            old = f.old,
            new = f.new,
        );
        out.push_str(&places(&f.places));
    }
    out
}

/// What changed that nothing else uses: still changed, for a reviewer to read.
fn quiet(impact: &Impact) -> String {
    let quiet: Vec<String> = impact
        .quiet
        .iter()
        .map(|q| {
            let gone = if q.removed { ", removed" } else { "" };
            format!("{} ({}:{}{gone})", q.name, q.path, q.line)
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
pub(super) fn radius(impact: &Impact) -> String {
    let quiet = quiet(impact);
    let old = old_forms(impact);
    let symbols = &impact.symbols;
    if symbols.is_empty() {
        return format!(
            "Nothing outside this change uses a declaration it changes or removes.\n{quiet}{old}"
        );
    }
    let mut out = String::from("name,at,uses,files,change,note\n");
    for symbol in symbols {
        let note = [
            ("removed", symbol.removed),
            ("by-name", symbol.ambiguous),
            ("by-string", symbol.by_string),
            ("exact", symbol.exact && !symbol.ambiguous),
        ]
        .iter()
        .filter(|(_, on)| *on)
        .map(|(note, _)| *note)
        .collect::<Vec<_>>()
        .join(" ");
        let _ = writeln!(
            out,
            "{},{}:{},{},{},{},{note}",
            symbol.name,
            symbol.path,
            symbol.line,
            symbol.uses,
            symbol.files,
            symbol.change.join(" ")
        );
    }
    if impact.truncated {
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

/// What one changed declaration can break, by the kind of change: its uses for a signature or
/// return, what reads its changed thrown value or string, a line for a change inside its body.
fn reach(symbol: &Altered) -> String {
    let name = &symbol.name;
    let change = &symbol.change;
    let mut out = String::new();
    if symbol.ambiguous && symbol.uses > MOST_BY_NAME {
        // Many uses of a name others share: listing some would read as callers.
        let _ = writeln!(
            out,
            "\n{name}: {} uses by name, not resolved; symbol {{\"name\": \"{name}\", \"at\": \"{}:{}\", \"show\": [\"callers\"]}}",
            symbol.uses, symbol.path, symbol.line
        );
    } else if !symbol.places.is_empty() {
        let _ = writeln!(out, "\n{name}:");
        out.push_str(&places(&symbol.places));
    }
    if !symbol.readers.is_empty() {
        let _ = writeln!(
            out,
            "\n{name} changed what it throws, returns or writes ({}): what reads it, not its {} uses, is what can break:",
            change.join(", "),
            symbol.uses
        );
        for r in &symbol.readers {
            let (what, lines) = (&r.what, r.uses);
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
            out.push_str(&places(&r.places));
        }
    } else if change
        .iter()
        .any(|k| matches!(k.as_str(), "throws" | "literal"))
        && !change.iter().any(|k| k == "signature")
    {
        let _ = writeln!(
            out,
            "\n{name} changed what it throws or writes, and no line outside the change reads its status, message, class or content type."
        );
    }
    if change.len() == 1 && change[0] == "body" {
        let _ = writeln!(
            out,
            "\n{name} changed only inside its body (not its signature, a thrown or returned value, or a string): its {} uses are counted, not listed. symbol with show callers lists them if what it computes changed.",
            symbol.uses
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
        let thrown: Altered = typed(
            &json!({"name": "requirePermissions", "uses": 252, "change": ["throws"], "places": [],
            "readers": [{"what": "status 429", "uses": 1, "places": [{"path": "docs/openapi.yaml", "line": 6, "text": "\"429\":"}]}]}),
        );
        assert_eq!(
            reach(&thrown),
            "\nrequirePermissions changed what it throws, returns or writes (throws): what reads it, not its 252 uses, is what can break:\nstatus 429 (1 line):\ndocs/openapi.yaml:6  \"429\":\n"
        );
        let body: Altered = typed(
            &json!({"name": "total", "uses": 2, "change": ["body"], "places": [], "readers": []}),
        );
        assert!(
            reach(&body).contains("total changed only inside its body"),
            "{}",
            reach(&body)
        );
    }

    /// A program reads the rows as the agent's table lists them: removed first, each once.
    #[test]
    fn impacts_data_is_its_rows_in_the_tables_order() {
        let row = |name: &str, uses: u64, removed: bool, ambiguous: bool| {
            json!({"name": name, "path": "a.ts", "line": 1, "uses": uses, "files": 1,
                "removed": removed, "ambiguous": ambiguous, "change": ["signature"], "places": []})
        };
        let found = json!({"symbols": [
            row("byName", 9, false, true), row("exact", 5, false, false),
            row("gone", 1, true, false), row("exact", 5, false, false),
        ], "quiet": [{"name": "helper", "path": "b.ts", "line": 9, "removed": false}]});
        let said = Impact::of(&found).said();
        let names: Vec<&str> = said.data["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["gone", "exact", "byName"]);
        assert!(
            said.text.starts_with("name,at,uses,files,change,note\ngone,a.ts:1,1,1,signature,removed\nexact,a.ts:1,5,1,signature,\nbyName,a.ts:1,9,1,signature,by-name\n"),
            "{}",
            said.text
        );
        assert_eq!(said.data["quiet"][0]["name"], "helper");
        assert_eq!(said.data["oldForms"], json!([]));
    }
}
