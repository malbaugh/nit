//! What a tool's call runs: its typed input read into operations, each run and answered under
//! its heading.

use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use serde_json::Value;

use super::defs::{
    ChecksIn, Def, DiffIn, GuidelineIn, ImpactIn, ReadIn, Scope, SearchIn, SourceIn, SymbolIn, Tool,
};
use super::source::Source;
use super::text::{capped, Shape, MOST, MOST_ANSWER, MOST_DIFF, SHAPE};
use super::{checks, diff, impact, read, source, symbol, At, Engine, Question, Toolset};
use crate::comments::CommentIn;
use crate::desk::{CommentsIn, ReplyIn};
use crate::guidelines::guideline_text;
use crate::place::place;

/// One operation a tool's call runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// What the change can break.
    Impact,
    /// The whole change by importance, from the `from`th file.
    WholeDiff {
        from: usize,
    },
    /// One changed file's diff.
    Diff {
        path: String,
    },
    /// A file's declarations.
    Outline {
        path: String,
    },
    /// Lines `start..=end` of a file.
    Read {
        path: String,
        start: u64,
        end: u64,
    },
    Definition(At),
    Callers(At),
    Hover(At),
    References {
        name: String,
    },
    /// Code by its shape, in the files `within` names.
    Structural {
        pattern: String,
        lang: Option<String>,
        within: Option<String>,
    },
    Grep {
        query: String,
        regex: bool,
    },
    MultiGrep {
        patterns: Vec<String>,
        constraints: Option<String>,
    },
    Find {
        query: String,
    },
    Checks,
    Source(Source),
    Guideline {
        path: String,
    },
}

impl Op {
    /// How long its answer may be, and how to get what a cut leaves out.
    fn room(&self) -> (usize, &'static str) {
        match self {
            Self::WholeDiff { .. } => (
                MOST_DIFF,
                "diff {\"offset\": N} goes on from the next file, diff {\"at\": \"path\"} shows one",
            ),
            Self::Diff { .. } => (MOST_DIFF, diff::FILE_REST),
            Self::Read { .. } => (MOST, "read on from the last line shown, \"path:start-end\""),
            Self::Outline { .. } => (
                MOST,
                "read the declarations you need by range, \"path:start-end\"",
            ),
            _ => (
                MOST,
                "narrow it with scope, or page its lists with limit and offset",
            ),
        }
    }

    /// The heading its answer goes under among several.
    fn heading(&self) -> &'static str {
        match self {
            Self::Definition(_) => "Definition",
            Self::References { .. } => "Uses",
            Self::Callers(_) => "Callers",
            Self::Hover(_) => "Type and docs",
            _ => "",
        }
    }
}

/// One operation with the shape its answer takes, and the heading it goes under when its tool
/// has more than one to say (its own when none is given here).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub op: Op,
    pub shape: Shape,
    pub heading: Option<String>,
}

impl Call {
    fn new(op: Op, shape: Shape) -> Self {
        Self {
            op,
            shape,
            heading: None,
        }
    }
}

/// A typed input from the call's arguments, or an instruction naming the field and the form.
fn input<T: for<'de> Deserialize<'de>>(def: &Def, args: &Value) -> Result<T, String> {
    serde_json::from_value(args.clone()).map_err(|e| {
        format!(
            "{}: {e}. The form: {}. Full usage: the tool's input schema.",
            def.name, def.example
        )
    })
}

/// The test folders `tests: false` leaves out of a search.
const TEST_FOLDERS: [&str; 3] = ["!test/", "!tests/", "!__tests__/"];

/// The most texts one search finds at once.
const MOST_FOUND: usize = 12;

/// What a call to a tool that reads runs, in order.
///
/// # Errors
/// An input that isn't the tool's, said with the form it takes; a tool that doesn't read.
pub fn plan(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    Ok(match def.tool {
        Tool::Impact => {
            let i: ImpactIn = input(def, args)?;
            let shape = Shape {
                kinds: i.kinds.unwrap_or_default(),
                ..Shape::of(&i.options)
            };
            vec![Call::new(Op::Impact, shape)]
        }
        Tool::Diff => plan_diff(def, args)?,
        Tool::Read => plan_read(def, args)?,
        Tool::Symbol => plan_symbol(def, args)?,
        Tool::Search => plan_search(def, args)?,
        Tool::Checks => {
            let i: ChecksIn = input(def, args)?;
            vec![Call::new(Op::Checks, Shape::of(&i.options))]
        }
        Tool::Source => plan_source(def, args)?,
        Tool::Guideline => {
            let i: GuidelineIn = input(def, args)?;
            vec![Call::new(Op::Guideline { path: i.at }, Shape::default())]
        }
        Tool::Review | Tool::Comment | Tool::Comments | Tool::Reply => {
            return Err(format!("{} reads nothing of the code", def.name))
        }
    })
}

/// What `diff` runs.
fn plan_diff(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    let i: DiffIn = input(def, args)?;
    let shape = Shape::of(&i.options);
    let Some(at) = &i.at else {
        let from = shape.offset;
        return Ok(vec![Call::new(Op::WholeDiff { from }, shape)]);
    };
    let paths = at.list();
    let several = paths.len() > 1;
    Ok(paths
        .iter()
        .map(|at| {
            let (path, _) = place(at);
            Call {
                heading: several.then(|| path.clone()),
                op: Op::Diff { path },
                shape: shape.clone(),
            }
        })
        .collect())
}

/// What a call to `review` is told wherever it reaches: `nit mcp` answers it.
const REVIEW_ELSEWHERE: &str =
    "review is answered by nit mcp, which serves these tools: call it there.";

/// What `read` runs.
fn plan_read(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    let i: ReadIn = input(def, args)?;
    let (path, lines) = place(&i.at);
    let op = match lines {
        None => Op::Outline { path },
        Some((start, Some(end))) => Op::Read { path, start, end },
        Some((line, None)) => Op::Read {
            path,
            start: line.saturating_sub(15).max(1),
            end: line + 30,
        },
    };
    Ok(vec![Call::new(op, Shape::of(&i.options))])
}

/// What `symbol` runs.
fn plan_symbol(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    let i: SymbolIn = input(def, args)?;
    let shape = Shape::of(&i.options);
    let show = i
        .show
        .unwrap_or_else(|| vec!["definition".into(), "uses".into()]);
    let at = i.at.as_deref().map(place);
    let mut calls = Vec::new();
    for s in &show {
        let positioned = || -> Result<At, String> {
            let Some((path, Some((line, _)))) = &at else {
                return Err(format!(
                    "symbol: show {s} needs `at`, the \"path:line\" where {} is written. Example: {{\"name\": \"{}\", \"at\": \"src/pay.ts:12\", \"show\": [\"{s}\"]}}",
                    i.name, i.name
                ));
            };
            Ok(At {
                path: path.clone(),
                line: *line,
                name: i.name.clone(),
                old: i.old.unwrap_or(false),
            })
        };
        let op = match s.as_str() {
            "definition" if at.as_ref().is_some_and(|(_, l)| l.is_some()) => {
                Op::Definition(positioned()?)
            }
            "definition" => continue,
            "uses" => Op::References {
                name: i.name.clone(),
            },
            "callers" => Op::Callers(positioned()?),
            "type" => Op::Hover(positioned()?),
            other => {
                return Err(format!(
                    "symbol: show has {other:?}; it takes definition, uses, callers, type. Example: {{\"name\": \"{}\", \"show\": [\"uses\"]}}",
                    i.name
                ))
            }
        };
        calls.push(Call::new(op, shape.clone()));
    }
    Ok(calls)
}

/// What `search` runs.
fn plan_search(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    let i: SearchIn = input(def, args)?;
    let scope = i.options.scope.as_ref().map_or_default(Scope::list);
    let no_tests = i.options.tests == Some(false);
    let shape = Shape::of(&i.options);
    if let Some(pattern) = i.pattern.filter(|p| !p.trim().is_empty()) {
        // The files to parse: the scope, with test folders left out when asked.
        let mut within = scope;
        if no_tests {
            within.extend(TEST_FOLDERS.map(String::from));
        }
        let op = Op::Structural {
            pattern,
            lang: i.lang,
            within: (!within.is_empty()).then(|| within.join(" ")),
        };
        return Ok(vec![Call::new(op, shape)]);
    }
    if i.find.is_empty() {
        return Err(r#"search: give find, one or several texts ({"find": ["Rate limit exceeded"]}), or pattern, code by its shape ({"pattern": "throw new Response($$$)"})"#.into());
    }
    if i.find.len() > MOST_FOUND && i.files != Some(true) && i.regex != Some(true) {
        return Err(format!(
            "search: find takes 1 to {MOST_FOUND} texts at once; it has {}.",
            i.find.len()
        ));
    }
    // The text search reads its own constraints before the text, and holds a file to all of
    // them: the files to leave out go with each search, and each place to look in is a search
    // of its own, answered under its own heading.
    let (mut out, within): (Vec<String>, Vec<String>) =
        scope.into_iter().partition(|s| s.starts_with('!'));
    if no_tests {
        out.extend(TEST_FOLDERS.map(String::from));
    }
    let text = |constraints: String| {
        if i.files == Some(true) {
            Op::Find {
                query: i.find.join(" "),
            }
        } else if i.find.len() == 1 || i.regex == Some(true) {
            Op::Grep {
                query: format!("{constraints} {}", i.find[0]).trim().to_owned(),
                regex: i.regex.unwrap_or(false),
            }
        } else {
            Op::MultiGrep {
                patterns: i.find.clone(),
                constraints: (!constraints.is_empty()).then_some(constraints),
            }
        }
    };
    if within.len() > 1 {
        return Ok(within
            .iter()
            .map(|place| {
                let kept: Vec<String> = std::iter::once(place.clone())
                    .chain(out.iter().cloned())
                    .collect();
                Call {
                    op: text(kept.join(" ")),
                    shape: Shape {
                        scope: kept,
                        no_tests: false,
                        ..shape.clone()
                    },
                    heading: Some(format!("in {place}")),
                }
            })
            .collect());
    }
    let constraints = within.into_iter().chain(out).collect::<Vec<_>>().join(" ");
    Ok(vec![Call::new(text(constraints), shape)])
}

/// What `source` runs.
fn plan_source(def: &Def, args: &Value) -> Result<Vec<Call>, String> {
    let i: SourceIn = input(def, args)?;
    let (path, lines) = match i.at.as_deref().map(place) {
        Some((path, lines)) => (
            Some(path),
            lines.map(|(start, end)| (start, end.unwrap_or(start + 60))),
        ),
        None => (None, None),
    };
    let ask = Source {
        package: i.package,
        find: i.find,
        path,
        lines,
    };
    Ok(vec![Call::new(Op::Source(ask), Shape::of(&i.options))])
}

/// Asks nit's reading of the code for one call, narrowed to the shape asked for, keeping the
/// notes it comes with (a language server still loading, or off and why).
pub(super) struct Ask<'a> {
    pub(super) engine: &'a Arc<dyn Engine>,
    notes: Mutex<Vec<String>>,
}

impl Ask<'_> {
    pub(super) async fn intel(&self, question: Question) -> Result<Value, String> {
        let mut found = Arc::clone(self.engine).intel(question).await?;
        SHAPE.with(|shape| shape.narrow(&mut found));
        if let Some(note) = found["intelNote"].as_str() {
            self.notes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(note.to_owned());
        }
        Ok(found)
    }
}

/// One call's answer, with a line for each language server it came without, cut to its room.
/// `Err` is a mistake in the call, shown to the agent as a tool error.
async fn run(tools: &Toolset, engine: &Arc<dyn Engine>, call: Call) -> Result<String, String> {
    let ask = Ask {
        engine,
        notes: Mutex::new(Vec::new()),
    };
    let (most, rest) = call.op.room();
    let text = SHAPE
        .scope(call.shape, run_op(tools, &ask, call.op))
        .await?;
    let mut notes = ask
        .notes
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    notes.dedup();
    let said = if notes.is_empty() {
        text
    } else {
        format!("{}\n{}\n", text.trim_end(), notes.join("\n"))
    };
    Ok(capped(&said, most, rest))
}

async fn run_op(tools: &Toolset, ask: &Ask<'_>, op: Op) -> Result<String, String> {
    let engine = ask.engine;
    Ok(match op {
        Op::Impact if engine.patch().await.trim().is_empty() => diff::no_change(engine.as_ref()),
        Op::Impact => {
            impact::backdated(engine.as_ref()).await
                + &impact::radius(&ask.intel(Question::Impact).await?)
        }
        Op::WholeDiff { from } => diff::whole(tools, ask, from).await,
        Op::Diff { path } => diff::file(tools, ask, &path).await?,
        Op::Outline { path } => {
            let now = Question::Symbols {
                path: path.clone(),
                old: false,
            };
            read::outline(&path, &ask.intel(now).await?)
        }
        Op::Read { path, start, end } => {
            let (_, base) = engine.scope();
            read::read_file(engine.root(), &path, Some(start), Some(end), Some(&base)).await?
        }
        Op::Definition(at) => {
            let (at, moved) = symbol::on_its_line(engine.root(), at).await;
            moved + &symbol::definition(ask, &at).await?
        }
        Op::Callers(at) => {
            let (at, moved) = symbol::on_its_line(engine.root(), at).await;
            moved + &symbol::callers(ask, &at).await?
        }
        Op::Hover(at) => {
            let (at, moved) = symbol::on_its_line(engine.root(), at).await;
            moved + &symbol::hover(ask, &at).await?
        }
        Op::References { name } => symbol::references(ask, &name).await?,
        Op::Structural {
            pattern,
            lang,
            within,
        } => {
            let shaped = Question::Structural {
                pattern: pattern.clone(),
                lang,
                within,
            };
            read::shaped(&pattern, ask.intel(shaped).await)?
        }
        Op::Grep { query, regex } => read::grep(engine, &query, regex).await,
        Op::MultiGrep {
            patterns,
            constraints,
        } => engine.multi_grep(&patterns, constraints.as_deref()).await,
        Op::Find { query } => engine.find(&query).await,
        Op::Checks => checks::checks_and_errors(engine).await,
        Op::Source(asked) => source::source(engine.root(), &asked).await?,
        Op::Guideline { path } => tools
            .guidelines()
            .and_then(|g| guideline_text(g, &path))
            .map_or_else(
                || format!("No guideline at {path} applies to this change."),
                |g| g.text.clone(),
            ),
    })
}

/// A tool's answer: its operations' answers, under headings when there are several. An
/// operation that fails says why under its heading; the tool fails only when all of them did.
///
/// # Errors
/// The input's, or every operation's, why.
pub(super) async fn answer(
    tools: &Toolset,
    engine: &Arc<dyn Engine>,
    def: &Def,
    args: &Value,
) -> Result<String, String> {
    match def.tool {
        Tool::Review => return Err(REVIEW_ELSEWHERE.into()),
        Tool::Comment => {
            let i: CommentIn = input(def, args)?;
            return engine.comment(&i.comments).await;
        }
        Tool::Comments => {
            let i: CommentsIn = input(def, args)?;
            return engine.open_comments(i.wait != Some(false)).await;
        }
        Tool::Reply => {
            let i: ReplyIn = input(def, args)?;
            return engine.reply(&i.id, &i.body).await;
        }
        _ => {}
    }
    let calls = plan(def, args)?;
    let several = calls.len() > 1;
    let mut parts = Vec::new();
    let mut failed = 0;
    let total = calls.len();
    for call in calls {
        let title = call
            .heading
            .clone()
            .unwrap_or_else(|| call.op.heading().to_owned());
        let text = run(tools, engine, call).await.unwrap_or_else(|why| {
            failed += 1;
            why
        });
        if several {
            parts.push(format!("== {title}\n{}", text.trim_end()));
        } else {
            parts.push(text);
        }
    }
    let joined = capped(
        &parts.join("\n\n"),
        MOST_ANSWER,
        "ask for one part at a time (show one thing, or a narrower scope)",
    );
    if failed == total {
        Err(joined)
    } else {
        Ok(joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::defs::Detail;
    use serde_json::json;

    fn planned(tool: &str, args: &Value) -> Result<Vec<Call>, String> {
        plan(crate::tools::defs::named(tool).unwrap(), args)
    }

    fn ops(tool: &str, args: &Value) -> Vec<Op> {
        planned(tool, args)
            .unwrap()
            .into_iter()
            .map(|c| c.op)
            .collect()
    }

    #[test]
    fn each_tool_maps_onto_its_operations() {
        let read = |path: &str, start, end| Op::Read {
            path: path.into(),
            start,
            end,
        };
        assert_eq!(
            ops("read", &json!({"at": "a.ts:10-20"})),
            [read("a.ts", 10, 20)]
        );
        assert_eq!(
            ops("read", &json!({"at": "a.ts"})),
            [Op::Outline {
                path: "a.ts".into()
            }]
        );
        assert_eq!(
            ops("read", &json!({"at": "a.ts:40"})),
            [read("a.ts", 25, 70)]
        );
        let at = At {
            path: "a.ts".into(),
            line: 4,
            name: "pay".into(),
            old: false,
        };
        let uses = Op::References { name: "pay".into() };
        assert_eq!(
            ops("symbol", &json!({"name": "pay", "at": "a.ts:4"})),
            [Op::Definition(at), uses.clone()]
        );
        assert_eq!(ops("symbol", &json!({"name": "pay"})), [uses]);
        assert_eq!(
            ops(
                "search",
                &json!({"find": ["a", "b"], "scope": "src/", "tests": false})
            ),
            [Op::MultiGrep {
                patterns: vec!["a".into(), "b".into()],
                constraints: Some("src/ !test/ !tests/ !__tests__/".into())
            }]
        );
        assert_eq!(
            ops("search", &json!({"find": ["a"]})),
            [Op::Grep {
                query: "a".into(),
                regex: false
            }]
        );
        // Two places to look in are two searches: the text search holds a file to every
        // constraint, so together they'd find nothing.
        let two = planned(
            "search",
            &json!({"find": ["a"], "scope": ["src/", "lib/", "!vendor/"]}),
        )
        .unwrap();
        let queries: Vec<(Op, Option<String>)> =
            two.into_iter().map(|c| (c.op, c.heading)).collect();
        let grep = |query: &str| Op::Grep {
            query: query.into(),
            regex: false,
        };
        assert_eq!(
            queries,
            [
                (grep("src/ !vendor/ a"), Some("in src/".into())),
                (grep("lib/ !vendor/ a"), Some("in lib/".into()))
            ]
        );
        let impact = planned(
            "impact",
            &json!({"kinds": ["throws"], "detail": "detailed"}),
        )
        .unwrap();
        assert_eq!(impact[0].op, Op::Impact);
        assert_eq!(impact[0].shape.kinds, ["throws"]);
        assert_eq!(impact[0].shape.detail, Detail::Detailed);
    }

    /// Errors are instructions: what was wrong, and the right form.
    #[test]
    fn a_wrong_call_says_what_to_send() {
        let e = planned("read", &json!({"path": "a.ts"})).unwrap_err();
        assert!(
            e.starts_with("read: missing field `at`")
                && e.contains(r#"{"at": "src/pay.ts:40-90"}"#),
            "{e}"
        );
        let e = planned("symbol", &json!({"name": "pay", "show": ["callers"]})).unwrap_err();
        assert!(
            e.contains("needs `at`") && e.contains(r#""at": "src/pay.ts:12""#),
            "{e}"
        );
        let e = planned("search", &json!({"find": []})).unwrap_err();
        assert!(e.contains(r#"{"find": ["Rate limit exceeded"]}"#), "{e}");
        let e = planned("search", &json!({"find": ["x"], "scope": 7})).unwrap_err();
        assert!(e.contains("scope to be a path or a glob"), "{e}");
        let thirteen: Vec<String> = (0..13).map(|i| i.to_string()).collect();
        let e = planned("search", &json!({ "find": thirteen })).unwrap_err();
        assert!(e.contains("1 to 12"), "{e}");
        let e = planned("impact", &json!({"detail": "brief"})).unwrap_err();
        assert!(e.contains("`concise`") && e.contains("`detailed`"), "{e}");
        assert!(planned("symbol", &json!({"name": "x", "show": ["nope"]}))
            .unwrap_err()
            .contains("definition, uses, callers, type"));
    }
}
