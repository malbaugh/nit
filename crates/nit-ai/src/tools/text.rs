//! How an answer is written: data a program reads, and the text an agent reads written from it,
//! shaped by the caller's options, places as `path:line`, and cut to what an agent's context
//! holds.

use std::fmt::Write;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::defs::{self, Detail, Options};

/// What one operation answers: its data, as a program calling the tool reads it, and the text
/// an agent reads, written from that data. `scope`, `tests` and `kinds` narrow both; `limit`,
/// `offset` and `detail` only how much of it the text says, since a program pages it itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub data: Value,
    pub text: String,
}

impl Said {
    /// As the context store keeps it.
    pub(super) fn kept(&self) -> Value {
        serde_json::json!({ "data": self.data, "text": self.text })
    }

    /// One the context store kept, when it is whole.
    pub(super) fn from_kept(kept: Value) -> Option<Self> {
        let Value::Object(mut kept) = kept else {
            return None;
        };
        let text = kept.remove("text")?.as_str()?.to_owned();
        let data = kept.remove("data").filter(Value::is_object)?;
        Some(Self { data, text })
    }

    /// `data`, which a tool always answers as an object, and the text written from it.
    pub(super) fn new(data: &impl Serialize, text: String) -> Self {
        let data = serde_json::to_value(data).unwrap_or(Value::Null);
        debug_assert!(data.is_object(), "a tool's data is an object: {data}");
        Self { data, text }
    }

    /// Words only: what a tool that writes, or a part with no data, answers.
    pub(super) fn words(text: String) -> Self {
        Self {
            data: Value::Null,
            text,
        }
    }
}

/// `value` as `T`, from an answer of nit's own reading of the code (the page's camelCase shapes):
/// what it lacks is `T`'s default, and null or an answer of another shape is `T::default()`.
/// Another shape fails the tests: the answer and the type disagree.
pub(super) fn typed<T: DeserializeOwned + Default>(value: &Value) -> T {
    if value.is_null() {
        return T::default();
    }
    serde_json::from_value(value.clone()).unwrap_or_else(|e| {
        debug_assert!(
            false,
            "{} doesn't read {value}: {e}",
            std::any::type_name::<T>()
        );
        T::default()
    })
}

/// A place in the code: `path:line`, what is there, and whether the change touches it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct Place {
    pub path: String,
    pub line: u64,
    /// The line, trimmed.
    pub text: String,
    /// The change touches this line.
    pub changed: bool,
    /// What it is when nit knows: "definition" for a declaration.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub kind: Option<String>,
    /// A declaration's first lines, from its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub snippet: Option<String>,
}

/// The most a tool says, in characters: the agent's context is the limit. A file's diff gets
/// more room than an answer the agent can narrow. Three answers together (review's first turn)
/// stay under the 50,000 characters past which Claude Code moves a result into a file.
pub(super) const MOST_DIFF: usize = 40_000;
pub(super) const MOST: usize = 15_000;
/// The most a whole answer of several parts says.
pub(super) const MOST_ANSWER: usize = 45_000;
/// The most places listed under one heading, unless the caller asks for another `limit`.
const MOST_PLACES: usize = 40;
/// The most places listed under one heading when every place is asked for.
const MOST_DETAILED: usize = 400;

/// How the caller wants an answer shaped: `scope` (path prefixes or `*.ext`, `!` to leave out),
/// `tests` (false leaves test files out), `limit` and `offset` for the places under each
/// heading, `detail`, and for `impact` `kinds` (which kinds of change to list).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shape {
    pub(super) scope: Vec<String>,
    pub(super) no_tests: bool,
    pub(super) limit: Option<usize>,
    pub(super) offset: usize,
    pub(super) detail: Detail,
    pub(super) kinds: Vec<String>,
}

tokio::task_local! {
    /// The shape of the answer being written: the places formatter reads it.
    pub(super) static SHAPE: Shape;
}

impl Shape {
    /// The shape a tool's options ask for.
    pub(super) fn of(options: &Options) -> Self {
        let count = |n: Option<u32>| n.and_then(|n| usize::try_from(n).ok());
        Self {
            scope: options.scope.as_ref().map_or_default(defs::Scope::list),
            no_tests: options.tests == Some(false),
            limit: count(options.limit).filter(|n| *n > 0),
            offset: count(options.offset).unwrap_or(0),
            detail: options.detail.unwrap_or_default(),
            kinds: Vec::new(),
        }
    }

    /// Whether a place in `path` is listed.
    pub(super) fn keeps(&self, path: &str) -> bool {
        let fits = |rule: &str| match rule.strip_prefix("*.") {
            Some(ext) => path.ends_with(&format!(".{ext}")),
            None => path.starts_with(rule) || path == rule,
        };
        let (out, within): (Vec<&String>, Vec<&String>) =
            self.scope.iter().partition(|r| r.starts_with('!'));
        let tests = self.no_tests
            && nit_repo::categories::category_by_path(path)
                == Some(nit_app::types::FileCategory::Test);
        !tests
            && !out.iter().any(|r| fits(&r[1..]))
            && (within.is_empty() || within.iter().any(|r| fits(r)))
    }

    /// `answer` narrowed: every list of places to the files kept, and `impact`'s rows to the
    /// kinds asked for and the files kept.
    pub(super) fn narrow(&self, answer: &mut Value) {
        match answer {
            Value::Array(items) => {
                items.retain(|item| {
                    let path = item["path"].as_str();
                    let kept = path.is_none_or(|p| self.keeps(p));
                    let kind = self.kinds.is_empty()
                        || item["change"].as_array().is_none_or(|c| {
                            c.iter().any(|k| self.kinds.iter().any(|w| k == w.as_str()))
                        });
                    kept && kind
                });
                for item in items.iter_mut() {
                    self.narrow(item);
                }
            }
            Value::Object(map) => map.values_mut().for_each(|v| self.narrow(v)),
            _ => {}
        }
    }
}

/// `text`, cut at `most` characters with a line saying how to get the `rest`.
pub(super) fn capped(text: &str, most: usize, rest: &str) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!(
            "{}\n(cut at {most} of {} characters: {rest})",
            &text[..at],
            text.chars().count()
        ),
        None => text.to_owned(),
    }
}

/// Places in the code as an agent reads them: `path:line  text` each, `*` after the line when
/// this change touches it. A declaration stands alone as `path:line` with its first lines under
/// it.
pub(super) fn places(all: &[Place]) -> String {
    let shape = SHAPE.try_with(Clone::clone).unwrap_or_default();
    let mut out = String::new();
    let most = shape.limit.unwrap_or(if shape.detail == Detail::Detailed {
        MOST_DETAILED
    } else {
        MOST_PLACES
    });
    for place in all.iter().skip(shape.offset).take(most) {
        let changed = if place.changed { "*" } else { "" };
        let (path, line) = (&place.path, place.line);
        if let Some(snippet) = &place.snippet {
            let _ = writeln!(out, "{path}:{line}{changed}");
            for line in snippet.lines() {
                let _ = writeln!(out, "  {line}");
            }
            continue;
        }
        let _ = writeln!(out, "{path}:{line}{changed}  {}", place.text);
    }
    let shown = shape.offset + most;
    if all.len() > shown {
        let _ = writeln!(
            out,
            "(+{} more: offset={shown} for the rest)",
            all.len() - shown
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shape(options: Value) -> Shape {
        Shape::of(&serde_json::from_value(options).unwrap())
    }

    /// The caller shapes an answer: scope, tests out, how many places from where, which kinds
    /// of `impact` rows.
    #[tokio::test]
    async fn the_caller_shapes_what_an_answer_lists() {
        let scoped = shape(json!({"scope": ["src/", "!src/gen/"], "tests": false}));
        assert!(
            scoped.keeps("src/a.ts") && !scoped.keeps("src/gen/b.ts") && !scoped.keeps("web/c.ts")
        );
        assert!(!scoped.keeps("src/a.test.ts") && !scoped.keeps("src/__tests__/a.ts"));
        assert!(shape(json!({"scope": "*.sql"})).keeps("db/m/1_a.sql"));
        let mut impact = json!({"symbols": [
            {"name": "a", "path": "src/a.ts", "change": ["throws"], "places": [{"path": "src/x.ts"}, {"path": "src/x.test.ts"}]},
            {"name": "b", "path": "src/b.ts", "change": ["body"], "places": []},
            {"name": "c", "path": "web/c.ts", "change": ["signature"], "places": []},
        ]});
        Shape {
            kinds: vec!["throws".into(), "signature".into()],
            ..shape(json!({"scope": "src/", "tests": false}))
        }
        .narrow(&mut impact);
        assert_eq!(impact["symbols"].as_array().unwrap().len(), 1, "{impact}");
        assert_eq!(
            impact["symbols"][0]["places"],
            json!([{"path": "src/x.ts"}])
        );
        let many: Vec<Place> = (1..=5)
            .map(|line| Place {
                path: "src/a.ts".into(),
                line,
                text: "x".into(),
                ..Place::default()
            })
            .collect();
        let page = SHAPE
            .scope(shape(json!({"limit": 2, "offset": 1})), async {
                places(&many)
            })
            .await;
        assert_eq!(
            page,
            "src/a.ts:2  x\nsrc/a.ts:3  x\n(+2 more: offset=3 for the rest)\n"
        );
    }

    #[test]
    fn a_cut_answer_says_how_much_and_how_to_get_the_rest() {
        assert_eq!(capped("short", 10, "x"), "short");
        assert_eq!(
            capped("0123456789abc", 10, "page it with offset"),
            "0123456789\n(cut at 10 of 13 characters: page it with offset)"
        );
    }
}
