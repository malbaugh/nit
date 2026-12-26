//! What nit knows about one name: its declaration, its uses, its callers and its type.

use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use super::plan::Ask;
use super::text::places;
use super::{At, Question};

/// Where the name at `at` is declared, through imports.
pub(super) async fn definition(ask: &Ask<'_>, at: &At) -> Result<String, String> {
    let found = ask.intel(Question::Definition(at.clone())).await?;
    let exact = found["source"] == "lsp";
    Ok(match places(&found["results"]) {
        none if none.is_empty() => format!("No declaration of {} found.", at.name),
        list if exact => list,
        // A line after the answer says why, when a server is off or loading.
        list => format!("{list}(nit's own reading)\n"),
    })
}

/// Every use of `name`, the change's lines first.
pub(super) async fn references(ask: &Ask<'_>, name: &str) -> Result<String, String> {
    let found = ask
        .intel(Question::References {
            name: name.to_owned(),
        })
        .await?;
    Ok(uses(&found, name))
}

/// Who calls the function at `at`: the language server's answer, or by nit's reading when it
/// has none.
pub(super) async fn callers(ask: &Ask<'_>, at: &At) -> Result<String, String> {
    let found = ask.intel(Question::Callers(at.clone())).await?;
    let list = places(&found["results"]);
    // No language server to ask, or one that found none (TypeScript with no tsconfig sees only
    // the open file): the name's uses by nit's reading, the calls among them.
    let why = match waiting(&found) {
        Some(_) if found["loading"] == true => "the language server is still loading",
        Some(_) => "no language server is on for this file",
        None if list.is_empty() => "the language server sees none",
        None => return Ok(list),
    };
    let name = at.name.as_str();
    let uses = ask
        .intel(Question::References {
            name: name.to_owned(),
        })
        .await?;
    Ok(
        if waiting(&found).is_none() && !called_elsewhere(&uses, &at.path, name) {
            format!("Nothing calls {name}.")
        } else {
            callers_by_name(why, uses, (&at.path, Some(at.line)), name)
        },
    )
}

/// The type and docs of the name at `at`.
pub(super) async fn hover(ask: &Ask<'_>, at: &At) -> Result<String, String> {
    let found = ask.intel(Question::Hover(at.clone())).await?;
    Ok(match (found["markdown"].as_str(), waiting(&found)) {
        (Some(markdown), _) => markdown.to_owned(),
        (None, Some(why)) => why.to_owned(),
        (None, None) => format!("Nothing known about {}.", at.name),
    })
}

/// An identifier's uses: the lines this change touches first.
pub(super) fn uses(found: &Value, name: &str) -> String {
    let mut out = String::new();
    for (title, key) in [
        ("Touched by this change", "changed"),
        ("Elsewhere", "untouched"),
        ("Same text, not checked to be the same thing", "text"),
    ] {
        let list = places(&found[key]);
        if !list.is_empty() {
            let _ = write!(out, "{title}:\n{list}");
        }
    }
    if found["truncated"] == true {
        out.push_str("(more than nit lists; narrow it with scope)\n");
    }
    if out.is_empty() {
        format!("No use of {name} found.")
    } else {
        out
    }
}

/// A name's uses narrowed to the ones that can be a call of `name` declared on `line` of `path`:
/// those in files of a language that shares names with it, not the declaration, calls (`name(`)
/// first. How many other languages' it left out.
fn calls_first(found: &mut Value, path: &str, line: Option<u64>, name: &str) -> usize {
    let lang = nit_core::Lang::from_path(path);
    let mut left_out = 0;
    for key in ["changed", "untouched", "text"] {
        let Some(list) = found[key].as_array_mut() else {
            continue;
        };
        list.retain(|place| !(place["path"] == path && place["line"].as_u64() == line));
        let before = list.len();
        list.retain(|place| {
            let theirs = place["path"].as_str().and_then(nit_core::Lang::from_path);
            match (lang, theirs) {
                (Some(ours), Some(theirs)) => ours.shares_names_with(theirs),
                _ => true,
            }
        });
        left_out += before - list.len();
        list.sort_by_key(|place| {
            let line = place["text"]
                .as_str()
                .or_else(|| place["snippet"].as_str())
                .unwrap_or("");
            !is_call(line, name)
        });
    }
    left_out
}

/// `callers` without a language server: the name's uses by nit's reading in files of the
/// declaration's language, calls first.
fn callers_by_name(why: &str, mut found: Value, at: (&str, Option<u64>), name: &str) -> String {
    let left_out = calls_first(&mut found, at.0, at.1, name);
    let mut by_name = uses(&found, name);
    if left_out > 0 {
        let _ = writeln!(
            by_name,
            "({left_out} uses in files of another language left out)"
        );
    }
    format!("Callers by nit's reading ({why}): {name}'s uses, the calls among them.\n{by_name}")
}

/// Whether a name's uses hold a call of it in code outside `path`.
fn called_elsewhere(uses: &Value, path: &str, name: &str) -> bool {
    ["changed", "untouched"]
        .iter()
        .filter_map(|key| uses[key].as_array())
        .flatten()
        .any(|place| {
            place["path"].as_str().is_some_and(|p| p != path)
                && place["text"].as_str().is_some_and(|t| is_call(t, name))
        })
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
        let uses = |path: &str, text: &str| {
            json!({"changed": [], "untouched": [
                {"path": "src/auth.ts", "line": 1, "text": "export function requirePermissions(user) {"},
                {"path": path, "line": 2, "text": text},
            ]})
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
        let mut found = json!({"untouched": [
            {"path": "src/occt.cc", "line": 294, "text": "static void mesh(const Shape &s) {"},
            {"path": "crates/mesh.rs", "line": 4, "text": "pub mesh: Mesh,"},
            {"path": "web/theme.ts", "line": 9, "text": "mesh: '#fff',"},
            {"path": "src/view.cc", "line": 7, "text": "auto m = shape.mesh;"},
            {"path": "src/occt.cc", "line": 325, "text": "return mesh (shape, tolerance);"},
            {"path": "src/occt.h", "line": 3, "text": "Mesh remesh(Shape s);"},
        ]});
        assert_eq!(calls_first(&mut found, "src/occt.cc", Some(294), "mesh"), 2);
        let lines: Vec<_> = found["untouched"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["line"].as_u64().unwrap())
            .collect();
        assert_eq!(lines, [325, 7, 3], "the declaration isn't a caller");
        assert!(!is_call("Mesh remesh(Shape s);", "mesh"));
    }
}
