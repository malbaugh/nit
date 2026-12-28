//! What nit knows about one name: its declaration, its uses, its callers and its type.

use std::fmt::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::plan::Ask;
use super::text::{places, typed, Place, Said};
use super::{At, Question};

/// Where a name is declared: `symbol`'s `definition`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Definition {
    pub places: Vec<Place>,
    /// A language server said so; else it is nit's own reading of imports and syntax.
    pub exact: bool,
}

/// Where the name at `at` is declared, through imports.
pub(super) async fn definition(ask: &Ask<'_>, at: &At) -> Result<Said, String> {
    let found = ask.intel(Question::Definition(at.clone())).await?;
    let found = Definition {
        places: typed(&found["results"]),
        exact: found["source"] == "lsp",
    };
    let text = match places(&found.places) {
        _ if found.places.is_empty() => format!("No declaration of {} found.", at.name),
        list if found.exact => list,
        // A line after the answer says why, when a server is off or loading.
        list => format!("{list}(nit's own reading)\n"),
    };
    Ok(Said::new(&found, text))
}

/// A name's uses in code, not comments or strings: `symbol`'s `uses`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Uses {
    /// On lines the change touches.
    pub changed: Vec<Place>,
    /// Elsewhere.
    pub untouched: Vec<Place>,
    /// The same text in files nit has no grammar for, not checked to be the same thing.
    pub text: Vec<Place>,
    /// There are more than nit lists.
    pub truncated: bool,
}

impl Uses {
    /// The lines this change touches first.
    fn text(&self, name: &str) -> String {
        let mut out = String::new();
        for (title, list) in [
            ("Touched by this change", &self.changed),
            ("Elsewhere", &self.untouched),
            ("Same text, not checked to be the same thing", &self.text),
        ] {
            let list = places(list);
            if !list.is_empty() {
                let _ = write!(out, "{title}:\n{list}");
            }
        }
        if self.truncated {
            out.push_str("(more than nit lists; narrow it with scope)\n");
        }
        if out.is_empty() {
            format!("No use of {name} found.")
        } else {
            out
        }
    }
}

/// Every use of `name`, the change's lines first.
pub(super) async fn references(ask: &Ask<'_>, name: &str) -> Result<Said, String> {
    let found = ask
        .intel(Question::References {
            name: name.to_owned(),
        })
        .await?;
    let uses: Uses = typed(&found);
    Ok(Said::new(&uses, uses.text(name)))
}

/// Who calls a function: `symbol`'s `callers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Callers {
    /// A language server answered: `places` are exact.
    pub exact: bool,
    /// The callers the language server found.
    pub places: Vec<Place>,
    /// With no language server, or one that found none while code elsewhere calls the name:
    /// its uses by nit's reading instead, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub by_name: Option<ByName>,
}

/// A name's uses by nit's reading, standing in for its callers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ByName {
    /// Why no language server's answer: "the language server is still loading", "no language
    /// server is on for this file", "the language server sees none".
    pub why: String,
    /// In files of the declaration's language, the declaration left out, calls first.
    pub uses: Uses,
    /// How many uses in files of another language were left out.
    pub left_out: usize,
}

impl Callers {
    fn text(&self, name: &str) -> String {
        let Some(by_name) = &self.by_name else {
            return if self.places.is_empty() {
                format!("Nothing calls {name}.")
            } else {
                places(&self.places)
            };
        };
        let mut uses = by_name.uses.text(name);
        if by_name.left_out > 0 {
            let _ = writeln!(
                uses,
                "({} uses in files of another language left out)",
                by_name.left_out
            );
        }
        format!(
            "Callers by nit's reading ({}): {name}'s uses, the calls among them.\n{uses}",
            by_name.why
        )
    }
}

/// Who calls the function at `at`: the language server's answer, or by nit's reading when it
/// has none.
pub(super) async fn callers(ask: &Ask<'_>, at: &At) -> Result<Said, String> {
    let found = ask.intel(Question::Callers(at.clone())).await?;
    let mut callers = Callers {
        exact: waiting(&found).is_none(),
        places: typed(&found["results"]),
        by_name: None,
    };
    // No language server to ask, or one that found none (TypeScript with no tsconfig sees only
    // the open file): the name's uses by nit's reading, the calls among them.
    let why = match waiting(&found) {
        Some(_) if found["loading"] == true => "the language server is still loading",
        Some(_) => "no language server is on for this file",
        None if callers.places.is_empty() => "the language server sees none",
        None => return Ok(Said::new(&callers, callers.text(&at.name))),
    };
    let name = at.name.as_str();
    let uses: Uses = typed(
        &ask.intel(Question::References {
            name: name.to_owned(),
        })
        .await?,
    );
    if waiting(&found).is_some() || called_elsewhere(&uses, &at.path, name) {
        let (uses, left_out) = calls_first(uses, &at.path, Some(at.line), name);
        callers.by_name = Some(ByName {
            why: why.to_owned(),
            uses,
            left_out,
        });
    }
    Ok(Said::new(&callers, callers.text(name)))
}

/// A name's type and docs: `symbol`'s `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct TypeDocs {
    /// As the language server writes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub markdown: Option<String>,
    /// Why there is none, when the language server is why.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub why: Option<String>,
}

/// The type and docs of the name at `at`.
pub(super) async fn hover(ask: &Ask<'_>, at: &At) -> Result<Said, String> {
    let found = ask.intel(Question::Hover(at.clone())).await?;
    let docs = TypeDocs {
        markdown: found["markdown"].as_str().map(str::to_owned),
        why: waiting(&found).map(str::to_owned),
    };
    let text = match (&docs.markdown, &docs.why) {
        (Some(markdown), _) => markdown.clone(),
        (None, Some(why)) => why.clone(),
        (None, None) => format!("Nothing known about {}.", at.name),
    };
    Ok(Said::new(&docs, text))
}

/// A name's uses narrowed to the ones that can be a call of `name` declared on `line` of `path`:
/// those in files of a language that shares names with it, not the declaration, calls (`name(`)
/// first; and how many other languages' it left out.
fn calls_first(mut uses: Uses, path: &str, line: Option<u64>, name: &str) -> (Uses, usize) {
    let lang = nit_core::Lang::from_path(path);
    let mut left_out = 0;
    for list in [&mut uses.changed, &mut uses.untouched, &mut uses.text] {
        list.retain(|place| !(place.path == path && Some(place.line) == line));
        let before = list.len();
        list.retain(
            |place| match (lang, nit_core::Lang::from_path(&place.path)) {
                (Some(ours), Some(theirs)) => ours.shares_names_with(theirs),
                _ => true,
            },
        );
        left_out += before - list.len();
        list.sort_by_key(|place| {
            let line = if place.text.is_empty() {
                place.snippet.as_deref().unwrap_or("")
            } else {
                &place.text
            };
            !is_call(line, name)
        });
    }
    (uses, left_out)
}

/// Whether a name's uses hold a call of it in code outside `path`.
fn called_elsewhere(uses: &Uses, path: &str, name: &str) -> bool {
    uses.changed
        .iter()
        .chain(&uses.untouched)
        .any(|place| place.path != path && is_call(&place.text, name))
}

/// Whether `line` calls `name`: the name, whole, then `(`.
fn is_call(line: &str, name: &str) -> bool {
    line.match_indices(name).any(|(at, _)| {
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let before = line[..at].chars().next_back().is_none_or(|c| !word(c));
        before && line[at + name.len()..].trim_start().starts_with('(')
    })
}

/// Why an answer is empty, when the language server is why.
fn waiting(answer: &Value) -> Option<&'static str> {
    if answer["loading"] == true {
        Some("The language server is still loading the project. Ask again shortly, or ask symbol for the uses.")
    } else if answer["note"].is_string() {
        Some("This needs a language server, and none is on for this file. Ask symbol for the uses instead.")
    } else {
        None
    }
}

/// Whether `line` has `name` as a whole identifier.
fn names(line: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    line.match_indices(name).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + name.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// The line nearest `line` (1-based) of `text` that has `name`, when `line` itself doesn't.
fn nearest(text: &str, line: u64, name: &str) -> Option<u64> {
    let lines: Vec<&str> = text.lines().collect();
    let has = |n: u64| {
        usize::try_from(n.checked_sub(1)?)
            .ok()
            .and_then(|i| lines.get(i))
            .is_some_and(|l| names(l, name))
            .then_some(n)
    };
    let most = lines.len() as u64;
    (0..=most).find_map(|d| has(line.saturating_sub(d)).or_else(|| has(line + d)))
}

/// `at` moved to the nearest line that has its name when its line doesn't (a line number a
/// little off is a dead end otherwise), with a sentence saying so; the file as it is now only,
/// which `read` serves.
pub(super) async fn on_its_line(root: &Path, at: At) -> (At, String) {
    if at.old {
        return (at, String::new());
    }
    let Ok(full) = nit_repo::git::safe_path(root, &at.path) else {
        return (at, String::new());
    };
    let Ok(text) = tokio::fs::read_to_string(&full).await else {
        return (at, String::new());
    };
    match nearest(&text, at.line, &at.name) {
        Some(line) if line == at.line => (at, String::new()),
        Some(line) => {
            let note = format!(
                "{} isn't on line {} of {}; this is for line {line}, the nearest that has it.\n",
                at.name, at.line, at.path
            );
            (At { line, ..at }, note)
        }
        None => {
            let note = format!(
                "{} has no {}: check the name, or find it with search.\n",
                at.path, at.name
            );
            (at, note)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A server that found no callers is checked against nit's reading: a call in another file
    /// means the server didn't see it; an import or the declaration's own file doesn't.
    #[test]
    fn calls_in_other_files_overrule_a_server_that_found_none() {
        let uses = |path: &str, text: &str| -> Uses {
            typed(&json!({"changed": [], "untouched": [
                {"path": "src/auth.ts", "line": 1, "text": "export function requirePermissions(user) {"},
                {"path": path, "line": 2, "text": text},
            ]}))
        };
        let name = "requirePermissions";
        let call = uses(
            "src/items.ts",
            "export const items = (u) => requirePermissions(u);",
        );
        assert!(called_elsewhere(&call, "src/auth.ts", name));
        let import = uses(
            "src/items.ts",
            "import { requirePermissions } from \"../auth\";",
        );
        assert!(!called_elsewhere(&import, "src/auth.ts", name));
        let own = uses("src/auth.ts", "requirePermissions(x);");
        assert!(!called_elsewhere(&own, "src/auth.ts", name));
    }

    #[test]
    fn a_line_without_the_name_moves_to_the_nearest_that_has_it() {
        let text = "fn a() {}\nlet x = 1;\n\nlet y = run(x);\nfn running() {}\n";
        assert_eq!(nearest(text, 4, "run"), Some(4));
        assert_eq!(nearest(text, 3, "run"), Some(4), "not running");
        assert_eq!(nearest(text, 1, "x"), Some(2));
        assert_eq!(nearest(text, 9, "x"), Some(4));
        assert_eq!(nearest(text, 2, "gone"), None);
    }

    #[tokio::test]
    async fn a_call_on_the_wrong_line_is_answered_for_its_names_line() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n\nfn run() {}\n").unwrap();
        let at = |line| At {
            path: "a.rs".into(),
            line,
            name: "run".into(),
            old: false,
        };
        let (moved, note) = on_its_line(dir.path(), at(1)).await;
        assert_eq!(moved.line, 3);
        assert!(
            note.starts_with("run isn't on line 1 of a.rs; this is for line 3"),
            "{note}"
        );
        let (same, quiet) = on_its_line(dir.path(), at(3)).await;
        assert_eq!((same.line, quiet.as_str()), (3, ""));
    }

    #[test]
    fn callers_without_a_language_server_keep_to_the_language_and_lead_with_calls() {
        let found: Uses = typed(&json!({"untouched": [
            {"path": "src/occt.cc", "line": 294, "text": "static void mesh(const Shape &s) {"},
            {"path": "crates/mesh.rs", "line": 4, "text": "pub mesh: Mesh,"},
            {"path": "web/theme.ts", "line": 9, "text": "mesh: '#fff',"},
            {"path": "src/view.cc", "line": 7, "text": "auto m = shape.mesh;"},
            {"path": "src/occt.cc", "line": 325, "text": "return mesh (shape, tolerance);"},
            {"path": "src/occt.h", "line": 3, "text": "Mesh remesh(Shape s);"},
        ]}));
        let (found, left_out) = calls_first(found, "src/occt.cc", Some(294), "mesh");
        assert_eq!(left_out, 2);
        let lines: Vec<u64> = found.untouched.iter().map(|p| p.line).collect();
        assert_eq!(lines, [325, 7, 3], "the declaration isn't a caller");
        assert!(!is_call("Mesh remesh(Shape s);", "mesh"));
    }
}
