//! What a tool's call runs: its typed input read into operations, each run and answered under
//! its heading.

use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::defs::{
    ChecksIn, Def, DiffIn, GuidelineIn, ImpactIn, ReadIn, Scope, SearchIn, SourceIn, SymbolIn, Tool,
};
use super::impact::Impact;
use super::source::Source;
use super::text::{capped, Said, Shape, MOST, MOST_ANSWER, MOST_DIFF, SHAPE};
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

    /// The key its data goes under in `symbol`'s, which answers several things about a name.
    fn key(&self) -> &'static str {
        match self {
            Self::Definition(_) => "definition",
            Self::References { .. } => "uses",
            Self::Callers(_) => "callers",
            Self::Hover(_) => "type",
            _ => "",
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
        Tool::Review | Tool::Execute | Tool::Comment | Tool::Comments | Tool::Reply => {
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
    /// Notes the answer's text is to end with.
    notes: Mutex<Vec<String>>,
    /// Notes the answer's text already says.
    told: Mutex<Vec<String>>,
}

impl Ask<'_> {
    fn new(engine: &Arc<dyn Engine>) -> Ask<'_> {
        Ask {
            engine,
            notes: Mutex::new(Vec::new()),
            told: Mutex::new(Vec::new()),
        }
    }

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

    /// A note the answer's text says itself, for its data.
    fn told(&self, note: &str) {
        if !note.trim().is_empty() {
            self.told
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(note.trim_end().to_owned());
        }
    }
}

/// One call's answer, and the notes it came with: on the reading it came from (a language
/// server loading or off), or on the call (a line moved to where the name is).
struct Ran {
    said: Said,
    notes: Vec<String>,
}

/// One call's answer, with a line for each language server it came without, its text cut to its
/// room. `Err` is a mistake in the call, shown to the agent as a tool error.
async fn run(tools: &Toolset, engine: &Arc<dyn Engine>, call: Call) -> Result<Ran, String> {
    let ask = Ask::new(engine);
    let (most, rest) = call.op.room();
    let mut said = SHAPE
        .scope(call.shape, run_op(tools, &ask, call.op))
        .await?;
    let mut notes = ask
        .notes
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    notes.dedup();
    if !notes.is_empty() {
        said.text = format!("{}\n{}\n", said.text.trim_end(), notes.join("\n"));
    }
    said.text = capped(&said.text, most, rest);
    let mut told = ask
        .told
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    told.extend(notes);
    Ok(Ran { said, notes: told })
}

/// A symbol's answer from the place its name is written: when `at`'s line doesn't have the
/// name, the nearest that does, said first.
async fn on_its_line<F>(ask: &Ask<'_>, at: At, answer: F) -> Result<Said, String>
where
    F: AsyncFnOnce(&Ask<'_>, &At) -> Result<Said, String>,
{
    let (at, moved) = symbol::on_its_line(ask.engine.root(), at).await;
    ask.told(&moved);
    let said = answer(ask, &at).await?;
    Ok(Said {
        text: moved + &said.text,
        ..said
    })
}

async fn run_op(tools: &Toolset, ask: &Ask<'_>, op: Op) -> Result<Said, String> {
    let engine = ask.engine;
    Ok(match op {
        Op::Impact if engine.patch().await.trim().is_empty() => {
            Said::new(&Impact::default(), diff::no_change(engine.as_ref()))
        }
        Op::Impact => {
            let backdated = impact::out_of_order(engine.as_ref()).await;
            Impact {
                backdated,
                ..Impact::of(&ask.intel(Question::Impact).await?)
            }
            .said()
        }
        Op::WholeDiff { from } => diff::whole(tools, ask, from).await,
        Op::Diff { path } => diff::file(tools, ask, &path).await?,
        Op::Outline { path } => {
            let now = Question::Symbols {
                path: path.clone(),
                old: false,
            };
            read::Outline::of(&path, &ask.intel(now).await?).said()
        }
        Op::Read { path, start, end } => {
            let (_, base) = engine.scope();
            let lines =
                read::read_file(engine.root(), &path, Some(start), Some(end), Some(&base)).await?;
            Said::new(&lines, lines.text())
        }
        Op::Definition(at) => on_its_line(ask, at, symbol::definition).await?,
        Op::Callers(at) => on_its_line(ask, at, symbol::callers).await?,
        Op::Hover(at) => on_its_line(ask, at, symbol::hover).await?,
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
        Op::Grep { query, regex } => read::grep(engine, &query, regex).await?,
        Op::MultiGrep {
            patterns,
            constraints,
        } => {
            let hits = engine.multi_grep(&patterns, constraints.as_deref()).await?;
            read::TextFound {
                hits,
                requoted: None,
            }
            .said(&patterns.join(" | "))
        }
        Op::Find { query } => read::FilesFound {
            files: engine.find(&query).await?,
        }
        .said(&query),
        Op::Checks => checks::checks_and_errors(engine).await,
        Op::Source(asked) => source::source(engine.root(), &asked).await?,
        Op::Guideline { path } => {
            let found = tools.guidelines().and_then(|g| guideline_text(g, &path));
            let text = found.map_or_else(
                || format!("No guideline at {path} applies to this change."),
                |g| g.text.clone(),
            );
            let guideline = Guideline {
                text: found.map(|g| g.text.clone()),
                path,
            };
            Said::new(&guideline, text)
        }
    })
}

/// A guideline file as the project's rules say it: `guideline`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Guideline {
    pub path: String,
    /// None when no guideline at `path` applies to this change.
    pub text: Option<String>,
}

/// A tool's answer: its operations' answers, under headings when there are several. An
/// operation that fails says why under its heading; the tool fails only when all of them did.
/// Its data is one object: the one answer's, `symbol`'s keyed by what it shows, `search`'s
/// lines in one list, `diff`'s files in one list; with the notes they came with, and why a part
/// that failed did, in `notes`.
///
/// # Errors
/// The input's, or every operation's, why.
pub(super) async fn answer(
    tools: &Arc<Toolset>,
    engine: &Arc<dyn Engine>,
    def: &Def,
    args: &Value,
) -> Result<Said, String> {
    match def.tool {
        Tool::Review => return Err(REVIEW_ELSEWHERE.into()),
        Tool::Execute => {
            return super::execute::execute(Arc::clone(tools), Arc::clone(engine), def, args).await
        }
        Tool::Comment => {
            let i: CommentIn = input(def, args)?;
            return engine.comment(&i.comments).await.map(Said::words);
        }
        Tool::Comments => {
            let i: CommentsIn = input(def, args)?;
            return engine
                .open_comments(i.wait != Some(false))
                .await
                .map(Said::words);
        }
        Tool::Reply => {
            let i: ReplyIn = input(def, args)?;
            return engine.reply(&i.id, &i.body).await.map(Said::words);
        }
        _ => {}
    }
    let calls = plan(def, args)?;
    // An answer read from the same code the same way before is the same answer: kept.
    let key = if keeps(def.tool) {
        kept_under(tools, engine.as_ref(), def, args).await
    } else {
        None
    };
    if let Some(key) = &key {
        if let Some(said) = engine.recall(key).await.and_then(Said::from_kept) {
            return Ok(said);
        }
    }
    let several = calls.len() > 1;
    let mut texts = Vec::new();
    let mut parts = Vec::new();
    let mut notes = Vec::new();
    for call in calls {
        let title = call
            .heading
            .clone()
            .unwrap_or_else(|| call.op.heading().to_owned());
        let key = call.op.key();
        let text = match run(tools, engine, call).await {
            Ok(Ran {
                said,
                notes: theirs,
            }) => {
                notes.extend(theirs);
                parts.push((key, said.data));
                said.text
            }
            Err(why) if several => {
                notes.push(format!("{title}: {why}"));
                why
            }
            Err(why) => {
                notes.push(why.clone());
                why
            }
        };
        if several {
            texts.push(format!("== {title}\n{}", text.trim_end()));
        } else {
            texts.push(text);
        }
    }
    let joined = capped(
        &texts.join("\n\n"),
        MOST_ANSWER,
        "ask for one part at a time (show one thing, or a narrower scope)",
    );
    // Every part failed (or there was none to run).
    if parts.is_empty() {
        return Err(joined);
    }
    let mut data = combined(def.tool, parts);
    notes.dedup();
    // Only a whole answer is kept: one with a note came from a server still loading, or lacks
    // a part that failed.
    let whole = notes.is_empty();
    if let Value::Object(fields) = &mut data {
        fields.insert("notes".into(), notes.into());
    }
    let said = Said { data, text: joined };
    if let Some(key) = key.filter(|_| whole) {
        engine.remember(&key, said.kept()).await;
    }
    Ok(said)
}

/// Whether a tool's answers are kept: those that take long to work out from code alone. Not
/// `checks` or `source`, which read GitHub and registries, nor `read` and `search`, which are
/// quick from the warm index.
fn keeps(tool: Tool) -> bool {
    matches!(tool, Tool::Impact | Tool::Diff | Tool::Symbol)
}

/// The key a tool's answer is kept under: everything it rests on (the engine's reading, the
/// run's patch, the tool and its input), hashed. None where the engine keeps nothing.
async fn kept_under(
    tools: &Toolset,
    engine: &dyn Engine,
    def: &Def,
    args: &Value,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    let reading = engine.reading().await?;
    let patch = tools.patch(engine).await;
    let mut hash = Sha256::new();
    for part in [reading.as_bytes(), patch.as_bytes(), def.name.as_bytes()] {
        hash.update(part);
        hash.update([0]);
    }
    hash.update(args.to_string().as_bytes());
    Some(
        hash.finalize()
            .iter()
            .fold(String::with_capacity(64), |mut hex, b| {
                let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
                hex
            }),
    )
}

/// One tool's data from its operations': see [`answer`].
fn combined(tool: Tool, parts: Vec<(&'static str, Value)>) -> Value {
    match tool {
        Tool::Symbol => Value::Object(
            parts
                .into_iter()
                .map(|(key, data)| (key.to_owned(), data))
                .collect(),
        ),
        Tool::Diff => {
            let mut files = Vec::new();
            for (_, data) in parts {
                match data {
                    // The whole change: its files already.
                    Value::Object(mut whole) if whole.contains_key("files") => {
                        if let Some(Value::Array(theirs)) = whole.remove("files") {
                            files.extend(theirs);
                        }
                    }
                    file => files.push(file),
                }
            }
            json!({ "files": files })
        }
        Tool::Search => merged(parts.into_iter().map(|(_, data)| data)),
        _ => parts.into_iter().next().map_or(json!({}), |(_, data)| data),
    }
}

/// One search's data from the searches of several scopes: their lines and files in one list,
/// each text's tally summed (the scopes' files differ), more when any had more.
fn merged(parts: impl Iterator<Item = Value>) -> Value {
    let mut out = serde_json::Map::new();
    for part in parts {
        let Value::Object(part) = part else { continue };
        for (key, value) in part {
            match (out.get_mut(&key), value) {
                (None, value) => {
                    out.insert(key, value);
                }
                (Some(Value::Bool(more)), Value::Bool(theirs)) => *more |= theirs,
                (Some(Value::Array(list)), Value::Array(theirs)) if key == "tallies" => {
                    for tally in theirs {
                        let same = list.iter_mut().find(|t| t["text"] == tally["text"]);
                        match same {
                            Some(t) => {
                                for n in ["lines", "files"] {
                                    let sum =
                                        t[n].as_u64().unwrap_or(0) + tally[n].as_u64().unwrap_or(0);
                                    t[n] = sum.into();
                                }
                            }
                            None => list.push(tally),
                        }
                    }
                }
                (Some(Value::Array(list)), Value::Array(theirs)) => list.extend(theirs),
                // The first scope's, for what is the same for every scope (a regex's error).
                (Some(_), _) => {}
            }
        }
    }
    Value::Object(out)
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
