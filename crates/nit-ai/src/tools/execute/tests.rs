use std::collections::HashMap;
use std::path::Path;

use async_trait::async_trait;
use nit_code::navigate::{FoundFile, Hits};

use super::*;
use crate::tools::canned::Canned;
use crate::tools::{defs, plan, Question};

/// The canned engine, keeping answers and the programs it ran as nit does.
#[derive(Default)]
struct Keeping {
    kept: Mutex<HashMap<String, Value>>,
    executed: Mutex<Vec<Executed>>,
    asked: AtomicUsize,
}

#[async_trait]
impl Engine for Keeping {
    async fn intel(self: Arc<Self>, question: Question) -> Result<Value, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Arc::new(Canned).intel(question).await
    }
    async fn patch(&self) -> Arc<String> {
        Canned.patch().await
    }
    async fn github(&self) -> Value {
        Canned.github().await
    }
    fn scope(&self) -> (String, String) {
        Canned.scope()
    }
    async fn grep(&self, query: &str, regex: bool) -> Result<Hits, String> {
        Canned.grep(query, regex).await
    }
    async fn multi_grep(&self, patterns: &[String], within: Option<&str>) -> Result<Hits, String> {
        Canned.multi_grep(patterns, within).await
    }
    async fn find(&self, query: &str) -> Result<Vec<FoundFile>, String> {
        Canned.find(query).await
    }
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    async fn reading(&self) -> Option<String> {
        Some("base abc, no servers".into())
    }
    async fn recall(&self, key: &str) -> Option<Value> {
        self.kept.lock().unwrap().get(key).cloned()
    }
    async fn remember(&self, key: &str, answer: Value) {
        self.kept.lock().unwrap().insert(key.to_owned(), answer);
    }
    async fn executed(&self, run: &Executed) {
        self.executed.lock().unwrap().push(run.clone());
    }
}

/// Runs `program` with the standing tools over the canned engine: its answer, and what was kept
/// of the run.
async fn ran(program: &str) -> (Result<Said, String>, Executed) {
    let engine = Arc::new(Keeping::default());
    let said = answer(
        &Arc::new(Toolset::Standing),
        &(Arc::clone(&engine) as Arc<dyn Engine>),
        defs::named("execute").unwrap(),
        &json!({ "program": program }),
    )
    .await;
    let executed = engine
        .executed
        .lock()
        .unwrap()
        .pop()
        .expect("a run is kept");
    (said, executed)
}

#[tokio::test]
async fn a_program_calls_the_tools_and_only_what_it_returns_comes_back() {
    let (said, executed) = ran("const found = await tools.search({ find: ['hello'] });
         return found.hits.map(h => `${h.path}:${h.line}`);")
    .await;
    let said = said.unwrap();
    assert_eq!(said.text, r#"["src/a.rs:1"]"#);
    assert_eq!(said.data["returned"], json!(["src/a.rs:1"]));
    assert_eq!(executed.calls.len(), 1);
    assert_eq!(executed.calls[0].tool, "search");
    assert_eq!(executed.calls[0].input, json!({ "find": ["hello"] }));
    assert_eq!(executed.failed, None);
    assert_eq!(executed.returned, Some(said.text.len()));
    assert!(executed
        .summary()
        .starts_with("execute: 1 tool call (search 1) in "));
}

#[tokio::test]
async fn typescript_runs_a_string_comes_back_as_it_is_and_logs_follow() {
    let (said, _) = ran("const names: string[] = ['a', 'b'];
         console.log('two names');
         return names.join(' and ');")
    .await;
    assert_eq!(said.unwrap().text, "a and b\n\nconsole.log:\ntwo names");
}

#[tokio::test]
async fn a_tools_error_is_one_the_program_catches_and_calls_run_side_by_side() {
    let (said, executed) = ran(
        "const [bad, good] = await Promise.allSettled([tools.read({}), tools.search({ find: ['x'] })]);
         return [bad.status, bad.reason.message.split('.')[0], good.status];",
    )
    .await;
    let said = said.unwrap();
    assert_eq!(said.data["returned"][0], "rejected");
    assert!(
        said.data["returned"][1]
            .as_str()
            .unwrap()
            .starts_with("read: read: missing field `at`"),
        "{}",
        said.text
    );
    assert_eq!(said.data["returned"][2], "fulfilled");
    assert_eq!(executed.calls.len(), 2);
    assert!(executed.calls.iter().any(|c| c.failed.is_some()));
}

#[tokio::test]
async fn a_program_reaches_only_the_tools_that_read() {
    let (said, _) = ran("return Object.keys(tools).sort();").await;
    assert_eq!(
        said.unwrap().data["returned"],
        json!(["checks", "diff", "impact", "read", "search", "source", "symbol"])
    );
    let (said, executed) = ran("await tools.comment({ comments: [] }); return 1;").await;
    let why = said.unwrap_err();
    assert!(
        why.contains("there is no tools.comment: the tools a program calls are impact, diff, read, symbol, search, checks, source"),
        "{why}"
    );
    assert_eq!(executed.calls.len(), 0);
    let (said, _) =
        ran("return typeof fetch + ' ' + typeof setTimeout + ' ' + typeof process;").await;
    assert_eq!(said.unwrap().text, "undefined undefined undefined");
    // require loads only what nit gives the program: nothing.
    let (said, _) = ran("require('fs'); return 1;").await;
    assert!(said.is_err());
}

#[tokio::test]
async fn types_gives_a_tools_data_as_typescript() {
    let (said, _) = ran("return types('diff');").await;
    let ts = said.unwrap().text;
    assert!(ts.contains("export type Diff = {"), "{ts}");
    assert!(ts.contains("export type FileChange = {"), "{ts}");
    assert!(
        ts.ends_with("type Data = (Diff) & { notes: string[] };\n"),
        "{ts}"
    );
    // Only what diff's data reaches.
    assert!(!ts.contains("export type Ci = {"), "{ts}");
    let (said, _) = ran("return types('comment');").await;
    assert!(said
        .unwrap_err()
        .contains("types takes a tool's name: impact, diff"));
}

#[tokio::test]
async fn a_program_that_fails_says_where_why_and_what_it_had_called() {
    let (said, executed) = ran("await tools.search({ find: ['x'] });\nnull.x;").await;
    let why = said.unwrap_err();
    assert!(
        why.starts_with("The program failed at line 2:1: TypeError: "),
        "{why}"
    );
    assert!(!why.contains("ExecutionFailure"), "{why}");
    assert!(
        why.contains("`types(\"diff\")` gives a tool's data"),
        "{why}"
    );
    assert!(
        why.ends_with("It had made 1 tool call (search 1)."),
        "{why}"
    );
    assert_eq!(executed.failed.as_deref(), Some(why.as_str()));
    let (said, _) = ran("return (").await;
    let why = said.unwrap_err();
    assert!(why.contains("ParseError"), "{why}");
    assert!(!why.contains("A field it read"), "{why}");
    // An error the program throws itself is said as it is, with no hint that isn't its.
    let (said, _) = ran("throw new Error('no callers to read');").await;
    let why = said.unwrap_err();
    assert!(
        why.starts_with("The program failed at line 1:")
            && why.contains(": Error: no callers to read\n"),
        "{why}"
    );
    assert!(!why.contains("A field it read"), "{why}");
}

#[tokio::test]
async fn limits_end_a_program_with_what_to_do_instead() {
    let (said, executed) =
        ran("for (let i = 0; i < 100; i++) await tools.search({ find: ['x'] });").await;
    let why = said.unwrap_err();
    assert!(why.contains("more than 60 tool calls"), "{why}");
    assert_eq!(executed.calls.len(), MOST_CALLS);
    let (said, _) = ran("return 'x'.repeat(60000);").await;
    let why = said.unwrap_err();
    assert!(why.contains("ResultLimitExceeded"), "{why}");
    assert!(why.contains("Return less than 45000 bytes"), "{why}");
    let (said, _) = ran("while (true) {}").await;
    let why = said.unwrap_err();
    assert!(why.contains("TimeoutExceeded"), "{why}");
    assert!(
        why.contains("leave the heavy reading to the tools"),
        "{why}"
    );
}

#[tokio::test]
async fn an_answer_is_kept_and_given_again_only_when_it_is_whole() {
    let engine = Arc::new(Keeping::default());
    let dyn_engine = Arc::clone(&engine) as Arc<dyn Engine>;
    let tools = Arc::new(Toolset::Standing);
    let impact = defs::named("impact").unwrap();
    let first = plan::answer(&tools, &dyn_engine, impact, &json!({}))
        .await
        .unwrap();
    let asked = engine.asked.load(Ordering::SeqCst);
    let again = plan::answer(&tools, &dyn_engine, impact, &json!({}))
        .await
        .unwrap();
    assert_eq!(again, first, "the same answer, byte for byte");
    assert_eq!(
        engine.asked.load(Ordering::SeqCst),
        asked,
        "not worked out again"
    );
    // Another input is another answer.
    plan::answer(&tools, &dyn_engine, impact, &json!({ "kinds": ["throws"] }))
        .await
        .unwrap();
    assert_eq!(engine.kept.lock().unwrap().len(), 2);
    // Callers came with a note (a server loading): not kept.
    let symbol = defs::named("symbol").unwrap();
    let callers = json!({ "name": "run", "at": "src/a.rs:3", "show": ["callers"] });
    plan::answer(&tools, &dyn_engine, symbol, &callers)
        .await
        .unwrap();
    assert_eq!(engine.kept.lock().unwrap().len(), 2);
    // Search is quick from the index: never kept.
    let search = defs::named("search").unwrap();
    plan::answer(&tools, &dyn_engine, search, &json!({ "find": ["x"] }))
        .await
        .unwrap();
    assert_eq!(engine.kept.lock().unwrap().len(), 2);
}

#[test]
fn every_tool_a_program_calls_has_its_data_declared() {
    for def in callable(&Toolset::Standing) {
        assert!(declared(def.name).is_some(), "{}", def.name);
    }
    assert!(declared("guideline").is_some());
}
