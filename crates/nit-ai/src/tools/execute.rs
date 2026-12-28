//! Code mode: `execute` runs an agent's program over the tools that read, so a question that
//! takes many calls (every changed file's diff, then the callers of what changed in each) is one
//! call, and only what the program returns reaches the agent's context.
//!
//! The program runs in psychoscript, a confined JavaScript (and TypeScript) VM in Rust: it reaches
//! nothing but `tools` and `types`, and each call goes through [`answer`], the same path an MCP
//! call takes, so a program can do nothing a call couldn't. Writes (`comment`, `reply`), `review`
//! (which changes what the tools answer for), the waiting `comments` and `execute` itself are not
//! callable.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use futures_util::FutureExt;
use psychoscript::{
    Clock, DiagnosticKind, Failure, HostError, HostFunction, HostResult, HostValue, Json, Limits,
    Namespace, Outcome, ProgramOptions, Resolved, Runtime,
};
use serde::Serialize;
use serde_json::{json, Value};

use super::defs::{Def, ExecuteIn, Tool};
use super::plan::answer;
use super::text::{Said, MOST_ANSWER};
use super::{Engine, Toolset};

/// The most tool calls one program makes.
pub const MOST_CALLS: usize = 60;
/// The most tool calls one program has waiting at once: `Promise.all` over 40 files asks 4 at a
/// time, so one program can't crowd out the reviewer's own requests.
const AT_ONCE: usize = 4;
/// How long a program may take, waiting on its tools included.
const WITHIN: Duration = Duration::from_secs(120);
/// How much CPU time the program's own code may use (its tools' isn't counted); a second in
/// the tests, which go past it.
const CPU_MS: u64 = if cfg!(test) { 1_000 } else { 20_000 };
/// The most memory the program's values may hold.
const MOST_HEAP: u64 = 64 * 1024 * 1024;
/// The longest program.
const MOST_PROGRAM: usize = 64 * 1024;
/// The most `console.log` output kept.
const MOST_LOGS: usize = 10_000;

/// What `types()` reads: each tool's data as TypeScript, written from the Rust types.
const DATA_D_TS: &str = include_str!("data.d.ts");

/// One tool call a program made.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool: String,
    #[cfg_attr(any(test, feature = "testing"), ts(type = "unknown"))]
    pub input: Value,
    /// How long it took, waiting its turn included.
    pub ms: u64,
    /// Why it failed, when it did: the program was told by an error it could catch.
    pub failed: Option<String>,
}

/// A program `execute` ran, as nit keeps it for the reviewer to look back on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Executed {
    pub program: String,
    pub calls: Vec<ToolCall>,
    /// From the start to the answer.
    pub ms: u64,
    /// How many bytes of answer went back, when it ended well.
    pub returned: Option<usize>,
    /// Why it failed, when it did.
    pub failed: Option<String>,
}

impl Executed {
    /// One line for nit's log: how many calls of which tools, how long, and how it ended.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut line = format!("execute: {}", tally(&self.calls));
        let _ = write!(line, " in {:.1} s", ms_as_secs(self.ms));
        match (&self.failed, self.returned) {
            (Some(why), _) => {
                let first = why.lines().next().unwrap_or_default();
                let _ = write!(line, ", failed: {first}");
            }
            (None, Some(bytes)) => {
                let _ = write!(line, ", {bytes} bytes back");
            }
            (None, None) => {}
        }
        line
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a duration in milliseconds, said to a tenth of a second"
)]
fn ms_as_secs(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// "12 tool calls (diff 1, symbol 11, 2 failed)", or "no tool calls".
fn tally(calls: &[ToolCall]) -> String {
    if calls.is_empty() {
        return "no tool calls".into();
    }
    let mut by_tool: BTreeMap<&str, usize> = BTreeMap::new();
    for c in calls {
        *by_tool.entry(c.tool.as_str()).or_default() += 1;
    }
    let mut each: Vec<String> = by_tool.iter().map(|(t, n)| format!("{t} {n}")).collect();
    let failed = calls.iter().filter(|c| c.failed.is_some()).count();
    if failed > 0 {
        each.push(format!("{failed} failed"));
    }
    let s = if calls.len() == 1 { "" } else { "s" };
    format!("{} tool call{s} ({})", calls.len(), each.join(", "))
}

/// The tools a program may call: the run's tools that only read and answer at once.
fn callable(tools: &Toolset) -> Vec<&'static Def> {
    tools
        .surface()
        .filter(|d| d.read_only)
        .filter(|d| !matches!(d.tool, Tool::Review | Tool::Comments | Tool::Execute))
        .collect()
}

/// What one program's tool calls share: the run's tools, what was called, and the turns.
struct Calls {
    tools: Arc<Toolset>,
    engine: Arc<dyn Engine>,
    made: Mutex<Vec<ToolCall>>,
    started: AtomicUsize,
    turns: tokio::sync::Semaphore,
}

impl Calls {
    fn made(&self) -> Vec<ToolCall> {
        self.made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// One call of `def` from the program: its data, or an error the program can catch.
    async fn call(self: Arc<Self>, def: &'static Def, args: Vec<HostValue>) -> HostResult {
        let input = match args.first() {
            None | Some(HostValue::Undefined | HostValue::Null) => json!({}),
            Some(given) => given.to_json().unwrap_or_else(|| json!({})),
        };
        if !input.is_object() {
            return Err(HostError::located(
                "TypeError",
                format!(
                    "tools.{} takes an object, its tool's input: {}",
                    def.name, def.example
                ),
            ));
        }
        if self.started.fetch_add(1, Ordering::SeqCst) >= MOST_CALLS {
            return Err(Failure::new(
                "ToolCallLimit",
                format!(
                    "the program asked for more than {MOST_CALLS} tool calls, the most one may make: ask about fewer places, or run a second program for the rest"
                ),
            )
            .into());
        }
        let started = Instant::now();
        let answered = {
            // The semaphore is never closed: a permit always comes.
            let _turn = self.turns.acquire().await;
            let asked = asked(
                Arc::clone(&self.tools),
                Arc::clone(&self.engine),
                def,
                input.clone(),
            );
            std::panic::AssertUnwindSafe(asked).catch_unwind().await
        };
        let answered = answered.unwrap_or_else(|panic| {
            Err(format!(
                "failed inside nit: {}. This is a bug in nit: report it at https://github.com/{}/issues",
                super::serve::panicked(panic.as_ref()),
                nit_app::REPO
            ))
        });
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let failed = answered.as_ref().err().cloned();
        self.made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(ToolCall {
                tool: def.name.to_owned(),
                input,
                ms,
                failed,
            });
        match answered {
            Ok(said) => Ok(HostValue::from_json(&said.data)),
            Err(why) => Err(HostError::located("Error", format!("{}: {why}", def.name))),
        }
    }
}

/// A tool's answer as a boxed future: a program's calls run [`answer`], which runs programs, so
/// the type has to be named somewhere.
fn asked(
    tools: Arc<Toolset>,
    engine: Arc<dyn Engine>,
    def: &'static Def,
    input: Value,
) -> BoxFuture<'static, Result<Said, String>> {
    Box::pin(async move { answer(&tools, &engine, def, &input).await })
}

/// `tools`, as the program sees it: a function for each tool it may call.
fn namespace(calls: &Arc<Calls>, callable: Vec<&'static Def>) -> Namespace {
    let names: Vec<&'static str> = callable.iter().map(|d| d.name).collect();
    let calls = Arc::clone(calls);
    Namespace::new(
        move |path| match path {
            [] => Ok(names.iter().map(|n| (*n).into()).collect()),
            _ => Ok(Vec::new()),
        },
        move |path| -> Resolved {
            let asked = path
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(".");
            let def = match path {
                [name] => callable.iter().find(|d| *name == d.name).copied(),
                _ => None,
            };
            let Some(def) = def else {
                let names: Vec<&str> = callable.iter().map(|d| d.name).collect();
                return Failure::missing(format!(
                    "there is no tools.{asked}: the tools a program calls are {}",
                    names.join(", ")
                ))
                .into();
            };
            let calls = Arc::clone(&calls);
            HostFunction::new_async(move |args, _| Arc::clone(&calls).call(def, args)).into()
        },
    )
}

/// `types(name)`: the TypeScript of what `tools.<name>` resolves to.
fn types(callable: &[&'static Def]) -> HostFunction {
    let names: Vec<&'static str> = callable.iter().map(|d| d.name).collect();
    HostFunction::new(move |args, _| -> HostResult {
        let asked = match args.first() {
            Some(HostValue::String(s)) => s.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        match declared(&asked).filter(|_| names.contains(&asked.as_str())) {
            Some(ts) => Ok(ts.into()),
            None => Err(HostError::located(
                "TypeError",
                format!("types takes a tool's name: {}", names.join(", ")),
            )),
        }
    })
}

/// The declarations `tool`'s data reaches in `data.d.ts`, in the file's order, and the type of
/// the data itself. None for a tool with no data.
fn declared(tool: &str) -> Option<String> {
    let blocks: Vec<(&str, &str)> = DATA_D_TS
        .split("\n\n")
        .filter_map(|block| {
            let name = block.split("export type ").nth(1)?;
            let end = name.find(|c: char| !c.is_alphanumeric() && c != '_')?;
            Some((&name[..end], block))
        })
        .collect();
    let (_, all) = blocks.iter().find(|(name, _)| *name == "ToolData")?;
    let prefix = format!("  {tool}: ");
    let data = all
        .lines()
        .find_map(|l| l.strip_prefix(&prefix))?
        .trim_end_matches(';');
    let mut reached: Vec<&str> = Vec::new();
    let mut waiting = vec![data];
    while let Some(text) = waiting.pop() {
        for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if reached.contains(&word) || word == "ToolData" {
                continue;
            }
            if let Some((name, block)) = blocks.iter().find(|(name, _)| *name == word) {
                reached.push(name);
                waiting.push(block);
            }
        }
    }
    let mut out: Vec<&str> = blocks
        .iter()
        .filter(|(name, _)| reached.contains(name))
        .map(|(_, block)| block.trim())
        .collect();
    let last = format!("/** What tools.{tool} resolves to. */\ntype Data = {data};");
    out.push(&last);
    Some(out.join("\n\n") + "\n")
}

/// The limits a program runs under.
fn limits() -> Limits {
    Limits {
        timeout_ms: Some(CPU_MS),
        clock: Clock::ThreadCpu,
        max_heap_bytes: Some(MOST_HEAP),
        max_source_bytes: Some(MOST_PROGRAM),
        max_result_bytes: Some(MOST_ANSWER),
        max_output_bytes: Some(MOST_LOGS),
        ..Limits::default()
    }
}

/// How a run ended, before it is said.
enum Ended {
    Ran(Outcome),
    /// Past [`WITHIN`], or stopped from outside.
    Stopped(String),
}

/// Runs `execute`'s program over the run's tools. Its answer is what the program returned
/// (a string as it is, anything else as JSON) and what it logged; a program that fails is a tool
/// error saying where and why, and which tools it had called.
///
/// # Errors
/// An input that isn't a program; a program that doesn't parse, throws, or goes past a limit.
pub(super) async fn execute(
    tools: Arc<Toolset>,
    engine: Arc<dyn Engine>,
    def: &Def,
    args: &Value,
) -> Result<Said, String> {
    let i: ExecuteIn = serde_json::from_value(args.clone()).map_err(|e| {
        format!(
            "{}: {e}. The form: {}. Full usage: the tool's input schema.",
            def.name, def.example
        )
    })?;
    if i.program.trim().is_empty() {
        return Err(format!(
            "execute: program is empty. The form: {}",
            def.example
        ));
    }
    let started = Instant::now();
    let callable = callable(&tools);
    let calls = Arc::new(Calls {
        tools,
        engine: Arc::clone(&engine),
        made: Mutex::new(Vec::new()),
        started: AtomicUsize::new(0),
        turns: tokio::sync::Semaphore::new(AT_ONCE),
    });
    let ended = run(&i.program, &calls, callable).await;
    let made = calls.made();
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let said = said(ended, &made);
    let executed = Executed {
        program: i.program,
        calls: made,
        ms,
        returned: said.as_ref().ok().map(|s| s.text.len()),
        failed: said.as_ref().err().cloned(),
    };
    engine.executed(&executed).await;
    said
}

/// Runs the program on its own task: a panic in the VM is an answer, and past [`WITHIN`] the run
/// and its tool calls in flight are dropped.
async fn run(program: &str, calls: &Arc<Calls>, callable: Vec<&'static Def>) -> Ended {
    let tools = namespace(calls, callable.clone());
    let types = types(&callable);
    let runtime = Runtime::make()
        .globals(move |_| {
            [
                ("tools", HostValue::from(tools.clone())),
                ("types", HostValue::from(types.clone())),
            ]
        })
        .limits(limits());
    let program = runtime.program(program, &ProgramOptions::new().typescript(true));
    let mut task = tokio::spawn(program.run_async());
    match tokio::time::timeout(WITHIN, &mut task).await {
        Ok(Ok(Ok(outcome))) => Ended::Ran(outcome),
        Ok(Ok(Err(_))) => Ended::Stopped("it was stopped".into()),
        Ok(Err(join)) => Ended::Stopped(match join.try_into_panic() {
            Ok(panic) => format!(
                "it failed inside nit: {}. This is a bug in nit: report it at https://github.com/{}/issues",
                super::serve::panicked(panic.as_ref()),
                nit_app::REPO
            ),
            Err(_) => "it was stopped".into(),
        }),
        Err(_) => {
            task.abort();
            Ended::Stopped(format!(
                "it ran past {} s, waiting on its tools included: ask about fewer places at once",
                WITHIN.as_secs()
            ))
        }
    }
}

/// The answer an agent reads: what the program returned and logged, or why it failed.
fn said(ended: Ended, made: &[ToolCall]) -> Result<Said, String> {
    let had_called = || {
        if made.is_empty() {
            String::new()
        } else {
            format!("\nIt had made {}.", tally(made))
        }
    };
    let outcome = match ended {
        Ended::Ran(outcome) => outcome,
        Ended::Stopped(why) => return Err(format!("The program failed: {why}.{}", had_called())),
    };
    let logs = outcome.log_lines();
    let returned = match outcome.json() {
        Ok(json) => json,
        Err(d) => {
            let at = d
                .location
                .map_or_else(String::new, |(line, col)| format!(" at line {line}:{col}"));
            let message = d.message_lossy();
            // A thrown error's message starts with its own name (`TypeError: …`): the kind
            // would only say that it was thrown.
            let mut why = if d.kind == DiagnosticKind::ExecutionFailure {
                format!("The program failed{at}: {message}")
            } else {
                format!("The program failed{at}: {}: {message}", d.kind.name())
            };
            if let Some(what) = remedy(&d.kind).or_else(|| hint(&message)) {
                let _ = write!(why, "\n{what}");
            }
            for suggestion in d.suggestions_lossy() {
                let _ = write!(why, "\n{suggestion}");
            }
            if !logs.is_empty() {
                let _ = write!(why, "\nIt logged:\n{}", logs.join("\n"));
            }
            return Err(why + &had_called());
        }
    };
    let mut text = match &returned {
        Json::String(s) => s.clone(),
        Json::Null if !logs.is_empty() => String::new(),
        Json::Null => {
            "The program returned nothing: end it with return and what you want back.".into()
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    if !logs.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str("console.log:\n");
        text.push_str(&logs.join("\n"));
    }
    if outcome.truncated {
        let _ = write!(
            text,
            "\n(console.log said more than {MOST_LOGS} bytes: the rest is cut.)"
        );
    }
    Ok(Said {
        data: json!({ "returned": returned, "logs": logs, "calls": made.len() }),
        text,
    })
}

/// What to do about a limit the program went past.
fn remedy(kind: &DiagnosticKind) -> Option<String> {
    Some(match kind {
        DiagnosticKind::TimeoutExceeded | DiagnosticKind::SliceExceeded => format!(
            "Its own code computed for more than {} s: leave the heavy reading to the tools.",
            CPU_MS / 1000
        ),
        DiagnosticKind::MemoryLimitExceeded
        | DiagnosticKind::ObjectLimitExceeded
        | DiagnosticKind::StringLimitExceeded => format!(
            "It held more than {} MB: keep only the fields you use of each answer.",
            MOST_HEAP / 1024 / 1024
        ),
        DiagnosticKind::ResultLimitExceeded => format!(
            "Return less than {MOST_ANSWER} bytes: the fields and rows you need, or counts."
        ),
        _ => return None,
    })
}

/// What to do about an error the program threw, when its message says a common mistake: a
/// field read from an answer that doesn't have it.
fn hint(message: &str) -> Option<String> {
    let missing = [
        "of undefined",
        "of null",
        "is not a function",
        "is not iterable",
    ];
    missing.iter().any(|m| message.contains(m)).then(|| {
        "A field it read isn't in that answer. Some come only with some inputs: `diff` gives \
             each file's hunks only for the files named in `at`. `types(\"diff\")` gives a \
             tool's data, its optional fields marked `?`."
            .to_owned()
    })
}

#[cfg(test)]
mod tests;
