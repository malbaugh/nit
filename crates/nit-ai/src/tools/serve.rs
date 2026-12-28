//! The tools served over MCP: one run's at `/mcp/<token>`, and what `nit mcp` answers itself
//! while no review is chosen.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
    GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListToolsResult,
    PaginatedRequestParams, Prompt, PromptMessage, PromptsCapability, Role, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Value};

use super::first_turn::{brief, FIRST_TURN};
use super::plan::answer;
use super::{Engine, Toolset};
use crate::skills::{skill_parts, skill_prompt, SKILLS};

/// What a panic said, when it said it in words.
pub(super) fn panicked(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("it panicked")
}

/// What the standing tools tell an agent when it connects.
const INSTRUCTIONS: &str = "Use for any code review: \"review this PR/branch/change\", \"is this ready to merge\", \"what does this break\", writing a PR description. Call review first, before git diff: it returns the changed files plus what a diff does not show: migrations dated out of order, SQL functions restated with their real difference, specs and code that read a status or message the change alters, the repository's rules for the changed files, and CI. Then diff instead of git diff, read instead of cat, search and symbol instead of grep. comment puts your findings in nit as drafts, when you are asked to. Asked to work through the reviewer's comments in nit: comments lists them, reply answers each once you've changed the code, and comments again waits for the next. Places are path:line in answers and inputs.";

/// What `nit mcp` answers itself while no review is chosen (started outside a repository, with
/// none open in nit): the handshake, the tools and the prompts as the standing tools list them,
/// and for any call, `why` there is no review and how to choose one. `None` for a notification.
#[must_use]
pub fn unreviewed(message: &Value, version: &str, why: &str) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": true}, "prompts": {}},
            "serverInfo": {"name": "nit", "version": version},
            "instructions": INSTRUCTIONS,
        }),
        // Protocol 2026-07-28 opens with this in place of initialize.
        "server/discover" => json!({
            "supportedVersions": SUPPORTED_VERSIONS,
            "capabilities": {"tools": {"listChanged": true}, "prompts": {}},
            "serverInfo": {"name": "nit", "version": version},
            "instructions": INSTRUCTIONS,
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": Toolset::Standing.tools()}),
        "prompts/list" => json!({"prompts": SKILLS.iter().map(|(name, skill)| {
            json!({"name": name, "description": skill_parts(skill).0})
        }).collect::<Vec<_>>()}),
        "prompts/get" => match SKILLS.iter().find(|(name, _)| params["name"] == *name) {
            Some((name, skill)) => {
                let (description, body) = skill_prompt(name, skill);
                json!({"description": description, "messages": [
                    {"role": "user", "content": {"type": "text", "text": body}}
                ]})
            }
            None => {
                return Some(json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": -32602, "message": "no such prompt"}}));
            }
        },
        "tools/call" => json!({"isError": true, "content": [{"type": "text", "text": format!(
            "No review is chosen yet{why}. Call review first with a target: a repository folder ({{\"target\": \"~/code/app\"}}), a pull request's URL, or, once a folder is chosen, a pull request number or a branch. Or open one in nit: the tools answer for the review it shows."
        )}]}),
        _ => {
            return Some(json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": "method not found"}}));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": complete(message, result)}))
}

/// The protocol revisions nit's tools speak, as `server/discover` lists them.
pub const SUPPORTED_VERSIONS: [&str; 5] = [
    "2024-11-05",
    "2025-03-26",
    "2025-06-18",
    "2025-11-25",
    "2026-07-28",
];

/// Whether a message is of protocol 2026-07-28 or later: it says so in its `_meta`.
#[must_use]
pub fn modern(message: &Value) -> bool {
    message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"]
        .as_str()
        .is_some_and(|v| v >= "2026-07-28")
}

/// A result as the message's revision writes it: from 2026-07-28 it says it is complete, and
/// what a client may keep says for how long and for whom. nit's is never kept: an update or a
/// chosen review changes it.
#[must_use]
pub fn complete(message: &Value, mut result: Value) -> Value {
    if modern(message) {
        if let Some(r) = result.as_object_mut() {
            r.insert("resultType".into(), json!("complete"));
            let method = message["method"].as_str().unwrap_or_default();
            if matches!(method, "server/discover" | "tools/list" | "prompts/list") {
                r.insert("ttlMs".into(), json!(0));
                r.insert("cacheScope".into(), json!("private"));
            }
        }
    }
    result
}

/// The runs whose tools are being served, by token.
#[derive(Default, Clone)]
pub struct Runs(Arc<Mutex<HashMap<String, Arc<Toolset>>>>);

/// A run's tools, served until this is dropped.
pub struct Opened {
    pub token: String,
    runs: Runs,
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.runs.lock().remove(&self.token);
    }
}

impl Runs {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Toolset>>> {
        // A map of tool sets: still sound after a panic elsewhere.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn open(&self, tools: Toolset) -> Opened {
        let token = nit_app::id::new_token();
        self.lock().insert(token.clone(), Arc::new(tools));
        Opened {
            token,
            runs: self.clone(),
        }
    }

    fn get(&self, token: &str) -> Option<Arc<Toolset>> {
        self.lock().get(token).cloned()
    }
}

/// One MCP request for the run `token` names. Stateless: nothing outlives the request, so a
/// closed run's tools answer nothing. With `locked`, the tools are listed and every call is
/// answered with it: the agent that asked is who can tell the person why.
pub async fn serve(
    runs: &Runs,
    token: &str,
    engine: Arc<dyn Engine>,
    version: &'static str,
    locked: Option<String>,
    req: Request<Body>,
) -> Response {
    let bearer = format!("Bearer {token}");
    let authorized = req
        .headers()
        .get(header::AUTHORIZATION)
        .is_some_and(|h| h.as_bytes() == bearer.as_bytes());
    let Some(tools) = runs.get(token).filter(|_| authorized) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let handler = Handler {
        tools,
        engine,
        version,
        locked,
    };
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Arc::new(NeverSessionManager::default()),
        config,
    );
    service.handle(req).await.map(Body::new)
}

#[derive(Clone)]
struct Handler {
    tools: Arc<Toolset>,
    engine: Arc<dyn Engine>,
    /// nit's version, as the binary knows it.
    version: &'static str,
    /// Why no call is answered, when none is.
    locked: Option<String>,
}

impl Handler {
    /// The tool `name`'s answer an agent reads, or why there is none.
    async fn called(&self, name: &str, args: &Value) -> Result<String, String> {
        if let Some(why) = &self.locked {
            return Err(why.clone());
        }
        if self.tools.is_standing() && name == FIRST_TURN {
            // nit mcp's first turn: not a tool an agent lists or calls.
            return Ok(brief(&self.engine).await.to_string());
        }
        let Some(def) = self.tools.answers(name) else {
            let names: Vec<&str> = self.tools.surface().map(|d| d.name).collect();
            return Err(format!(
                "There is no tool {name:?} here. The tools: {}.",
                names.join(", ")
            ));
        };
        // The text only: a client that finds data beside it shows its model the data instead
        // (Codex does), and the text is what the tools are written to say.
        answer(&self.tools, &self.engine, def, args)
            .await
            .map(|said| said.text)
    }
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        // The list can change: an update brings new tools, and `nit mcp` says so when it finds a
        // new nit behind it, so a client asks for the list again instead of keeping its copy.
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .build();
        let mut info = if self.tools.is_standing() {
            capabilities.prompts = Some(PromptsCapability::default());
            ServerConfig::new(capabilities).with_instructions(INSTRUCTIONS)
        } else {
            ServerConfig::new(capabilities)
        };
        info.server_info = Implementation::new("nit", self.version);
        info
    }

    /// The skills, for the standing tools only: a run's own agent has its instructions.
    #[allow(
        clippy::unused_async_trait_impl,
        reason = "rmcp's trait declares it async"
    )]
    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let prompts = if self.tools.is_standing() {
            SKILLS
                .iter()
                .map(|(name, skill)| Prompt::new(*name, Some(skill_parts(skill).0), None))
                .collect()
        } else {
            Vec::new()
        };
        Ok(ListPromptsResult::with_all_items(prompts))
    }

    #[allow(
        clippy::unused_async_trait_impl,
        reason = "rmcp's trait declares it async"
    )]
    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let skill = SKILLS
            .iter()
            .find(|(name, _)| *name == request.name)
            .filter(|_| self.tools.is_standing());
        let Some((name, skill)) = skill else {
            return Err(ErrorData::invalid_params(
                format!("no prompt {}", request.name),
                None,
            ));
        };
        let (description, body) = skill_prompt(name, skill);
        let result = GetPromptResult::new(vec![PromptMessage::new_text(Role::User, body)])
            .with_description(description);
        Ok(result.into())
    }

    #[allow(
        clippy::unused_async_trait_impl,
        reason = "rmcp's trait declares it async"
    )]
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = self.tools.tools();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = Value::Object(request.arguments.unwrap_or_default());
        let name = request.name.as_ref();
        let asked = std::panic::AssertUnwindSafe(self.called(name, &args));
        // A tool that panics answers with why: the call would otherwise wait for good.
        let said = futures_util::FutureExt::catch_unwind(asked)
            .await
            .unwrap_or_else(|panic| {
                Err(format!(
                    "{name} failed inside nit: {}. This is a bug in nit: report it at https://github.com/{}/issues. The other tools still answer.",
                    panicked(panic.as_ref()),
                    nit_app::REPO
                ))
            });
        let result = match said {
            Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guidelines::Guidelines;
    use crate::skills::skill_files;
    use crate::tools::canned::Canned;
    use nit_code::navigate::{FoundFile, Hits};

    /// nit's `/mcp/{token}` route on a real port, with canned search.
    async fn serving(runs: Runs) -> String {
        serving_locked(runs, None).await
    }

    async fn serving_locked(runs: Runs, locked: Option<&'static str>) -> String {
        serving_engine(runs, locked, Arc::new(Canned)).await
    }

    async fn serving_engine(
        runs: Runs,
        locked: Option<&'static str>,
        engine: Arc<dyn Engine>,
    ) -> String {
        let app = axum::Router::new().route(
            "/mcp/{token}",
            axum::routing::any(
                move |axum::extract::Path(token): axum::extract::Path<String>,
                      req: Request<Body>| {
                    let runs = runs.clone();
                    let locked = locked.map(str::to_owned);
                    let engine = Arc::clone(&engine);
                    async move { serve(&runs, &token, engine, "0.0.0", locked, req).await }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(listener, app).await });
        base
    }

    async fn rpc(url: &str, token: &str, body: Value) -> (u16, Value) {
        let response = reqwest::Client::new()
            .post(url)
            .header("authorization", format!("Bearer {token}"))
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-06-18")
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    fn review() -> Toolset {
        Toolset::Review {
            patch: Arc::new(String::new()),
            guidelines: Guidelines::default(),
        }
    }

    fn guide() -> Toolset {
        Toolset::Guide {
            patch: Arc::new(String::new()),
        }
    }

    /// One of the tools' answer, and whether it is an error.
    async fn used(url: &str, token: &str, tool: &str, arguments: Value) -> (String, bool) {
        let call = json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
        let (_, called) = rpc(url, token, call).await;
        let text = called["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{called}"));
        (text.to_owned(), called["result"]["isError"] == true)
    }

    async fn names(url: &str, token: &str) -> Vec<String> {
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let (_, listed) = rpc(url, token, list).await;
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Each tool answers by its name: the same list call after call, a wrong input said with
    /// the form it takes, and review left to nit mcp.
    #[tokio::test]
    async fn a_runs_tools_answer_by_name_and_say_how_to_call_them() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let run = runs.open(review());
        let url = format!("{base}/mcp/{}", run.token);
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let (_, listed) = rpc(&url, &run.token, list).await;
        // The list is byte for byte the same, call after call: a client caches it.
        let (_, again) = rpc(
            &url,
            &run.token,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        )
        .await;
        assert_eq!(again["result"], listed["result"]);
        assert_eq!(
            used(
                &url,
                &run.token,
                "search",
                json!({"find": ["hello"], "scope": "src/"})
            )
            .await,
            ("src/a.rs:1: grep src/ hello false".to_owned(), false)
        );
        let (outline, _) = used(&url, &run.token, "read", json!({"at": "src/a.rs"})).await;
        assert!(
            outline.starts_with("src/a.rs:3-9 function run"),
            "{outline}"
        );
        let (wrong, error) = used(&url, &run.token, "read", json!({"path": "src/a.rs"})).await;
        assert!(error && wrong.contains("missing field `at`"), "{wrong}");
        let (none, error) = used(&url, &run.token, "review", json!({})).await;
        assert!(error && none.contains("nit mcp"), "{none}");
        let thirteen = vec!["a"; 13];
        let (bad, error) = used(&url, &run.token, "search", json!({ "find": thirteen })).await;
        assert!(error && bad.contains("1 to 12"), "{bad}");
    }

    #[tokio::test]
    async fn a_runs_tools_are_listed_and_callable_with_its_token() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let run = runs.open(review());
        let url = format!("{base}/mcp/{}", run.token);

        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}});
        let (status, hello) = rpc(&url, &run.token, init).await;
        assert_eq!(status, 200, "{hello}");
        assert_eq!(hello["result"]["serverInfo"]["name"], "nit");
        // A co-review's tools: one job each, the guideline among them.
        assert_eq!(
            names(&url, &run.token).await,
            [
                "impact",
                "diff",
                "read",
                "symbol",
                "search",
                "checks",
                "source",
                "guideline",
                "execute"
            ]
        );
        // A program over the same tools, answered as any tool is.
        let program =
            "const found = await tools.search({ find: ['hello'] });\nreturn found.hits.length;";
        assert_eq!(
            used(&url, &run.token, "execute", json!({"program": program})).await,
            ("1".to_owned(), false)
        );
        let (why, failed) = used(&url, &run.token, "execute", json!({"program": "return ("})).await;
        assert!(
            failed && why.starts_with("The program failed at line"),
            "{why}"
        );
        assert_eq!(
            used(&url, &run.token, "search", json!({"find": ["src/ hello"]})).await,
            ("src/a.rs:1: grep src/ hello false".to_owned(), false)
        );
        assert_eq!(review().names(), names(&url, &run.token).await);
        assert!(Toolset::Standing.names().contains(&"review".to_owned()));
    }

    /// A review whose search panics.
    struct Panics;

    #[async_trait::async_trait]
    impl Engine for Panics {
        async fn grep(&self, _: &str, _: bool) -> Result<Hits, String> {
            panic!("the index is gone")
        }
        async fn multi_grep(&self, _: &[String], _: Option<&str>) -> Result<Hits, String> {
            panic!("the index is gone")
        }
        async fn find(&self, _: &str) -> Result<Vec<FoundFile>, String> {
            panic!("the index is gone")
        }
        async fn intel(self: Arc<Self>, _: crate::tools::Question) -> Result<Value, String> {
            Ok(Value::Null)
        }
        async fn patch(&self) -> Arc<String> {
            Arc::default()
        }
        async fn github(&self) -> Value {
            Value::Null
        }
        fn scope(&self) -> (String, String) {
            ("feature".into(), "main".into())
        }
        fn root(&self) -> &std::path::Path {
            std::path::Path::new("/nonexistent")
        }
    }

    /// A tool that panics says so as a tool error, and the call doesn't wait for good.
    #[tokio::test]
    async fn a_tool_that_panics_answers_with_why() {
        let runs = Runs::default();
        let base = serving_engine(runs.clone(), None, Arc::new(Panics)).await;
        let run = runs.open(review());
        let url = format!("{base}/mcp/{}", run.token);
        let call = used(&url, &run.token, "search", json!({"find": ["x"]}));
        let (why, error) = tokio::time::timeout(std::time::Duration::from_secs(10), call)
            .await
            .expect("the call answered");
        assert!(
            error && why.starts_with("search failed inside nit: the index is gone."),
            "{why}"
        );
    }

    #[tokio::test]
    async fn the_reading_guide_gets_only_diff() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let run = runs.open(guide());
        let url = format!("{base}/mcp/{}", run.token);
        assert_eq!(names(&url, &run.token).await, ["diff"]);
        let (no, error) = used(&url, &run.token, "search", json!({"find": ["x"]})).await;
        assert!(error && no.contains("The tools: diff."), "{no}");
    }

    #[tokio::test]
    async fn a_wrong_token_or_a_closed_run_gets_nothing() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let run = runs.open(guide());
        let url = format!("{base}/mcp/{}", run.token);
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert_eq!(rpc(&url, "not-the-token", list.clone()).await.0, 404);
        let token = run.token.clone();
        drop(run);
        assert_eq!(rpc(&url, &token, list).await.0, 404);
    }

    #[tokio::test]
    async fn locked_tools_are_listed_and_every_call_says_why() {
        let runs = Runs::default();
        let base = serving_locked(runs.clone(), Some("part of nit Pro")).await;
        let run = runs.open(Toolset::Standing);
        let (url, token) = (format!("{base}/mcp/{}", run.token), run.token.as_str());
        assert_eq!(names(&url, token).await[0], "review");
        for (tool, arguments) in [
            ("read", json!({"at": "a.rs"})),
            ("search", json!({"find": ["run"]})),
        ] {
            assert_eq!(
                used(&url, token, tool, arguments).await,
                ("part of nit Pro".to_owned(), true)
            );
        }
    }

    #[tokio::test]
    async fn the_standing_tools_read_the_code_and_the_patch_as_it_is_now() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let run = runs.open(Toolset::Standing);
        let (url, token) = (format!("{base}/mcp/{}", run.token), run.token.as_str());
        assert_eq!(
            names(&url, token).await,
            [
                "review", "impact", "diff", "read", "symbol", "search", "checks", "source",
                "execute", "comment", "comments", "reply"
            ]
        );
        let said = |tool: &'static str, arguments: Value| {
            let url = url.clone();
            async move { used(&url, token, tool, arguments).await.0 }
        };
        let definition =
            json!({"name": "run", "at": "src/a.rs:7", "old": true, "show": ["definition"]});
        assert_eq!(
            said("symbol", definition).await,
            "src/a.rs:7  Definition(At { path: \"src/a.rs\", line: 7, name: \"run\", old: true })\n"
        );
        assert_eq!(
            said("symbol", json!({"name": "run", "show": ["uses"]})).await,
            "Touched by this change:\nsrc/a.rs:7*  References { name: \"run\" }\n"
        );
        let callers = said(
            "symbol",
            json!({"name": "run", "at": "src/a.rs:3", "show": ["callers"]}),
        )
        .await;
        assert!(
            callers.starts_with(
                "Callers by nit's reading (no language server is on for this file): run's uses"
            ) && callers.contains("src/a.rs:7*"),
            "{callers}"
        );
        // Said once, after the answer: the reading it came from, and why.
        assert!(
            callers.ends_with("\nTypeScript server is loading this project for the agent, so this is nit's own reading.\n"),
            "{callers}"
        );
        assert_eq!(
            said("read", json!({"at": "src/a.rs"})).await,
            "src/a.rs:3-9 function run\n"
        );
        assert_eq!(
            said("diff", json!({"at": "src/a.rs"})).await,
            "src/a.rs by syntax: 1 of 2 hunks change code.\n\nSkip, nothing real changed:\n- hunk 2 (lines 30-31): formatting only (layout)\n- lines 1-4 only moved, unchanged, to 20-23\n\nReal changes (old line -, new line +, changed tokens «so»):\nhunk 1 (lines 10-12), the rest formatting (layout):\n   10-     pay(amount)\n   10+     pay(amount «*» «100»)\n"
        );
        assert_eq!(
            said("impact", json!({})).await,
            "name,at,uses,files,change,note\nrun,src/a.rs:3,1,1,,removed\n\nrun:\nsrc/a.rs:7  \n\nAlso changed, used nowhere outside the change: helper (src/b.rs:9)\n\nNext: read a call site with read (path:line); symbol with show callers for exact callers; diff for what changed in a file.\n"
        );
    }

    #[tokio::test]
    async fn the_standing_tools_offer_the_skills_as_prompts_and_a_runs_tools_dont() {
        let runs = Runs::default();
        let base = serving(runs.clone()).await;
        let standing = runs.open(Toolset::Standing);
        let run = runs.open(review());
        let ask = |run: &Opened, method: &str, params: Value| {
            let url = format!("{base}/mcp/{}", run.token);
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let token = run.token.clone();
            async move { rpc(&url, &token, body).await.1 }
        };
        let init = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}});

        let hello = ask(&standing, "initialize", init.clone()).await;
        let instructions = hello["result"]["instructions"].as_str().unwrap();
        assert!(instructions.contains("Call review first, before git diff"));
        assert!(
            hello["result"]["capabilities"]["prompts"].is_object(),
            "{hello}"
        );
        assert_eq!(
            hello["result"]["capabilities"]["tools"]["listChanged"], true,
            "a client is told the list can change: {hello}"
        );
        let listed = ask(&standing, "prompts/list", json!({})).await;
        let names: Vec<_> = listed["result"]["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, SKILLS.map(|(name, _)| name), "{listed}");
        let description = listed["result"]["prompts"][0]["description"].as_str();
        assert!(description.is_some_and(|d| d.starts_with("Review a pull request")));
        let got = ask(&standing, "prompts/get", json!({"name": "nit-review-pr"})).await;
        let body = got["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{got}"));
        assert!(
            body.contains("`impact`") && !body.starts_with("---"),
            "{body}"
        );
        // A client can't read the files beside SKILL.md, so the prompt carries them.
        for (path, file) in skill_files("nit-review-pr").into_iter().skip(1) {
            assert!(
                body.contains(&format!("\n# {path} (beside SKILL.md)\n\n{file}")),
                "{path}"
            );
        }

        let hello = ask(&run, "initialize", init).await;
        assert!(hello["result"]["instructions"].is_null(), "{hello}");
        let listed = ask(&run, "prompts/list", json!({})).await;
        assert_eq!(listed["result"]["prompts"], json!([]), "{listed}");
        let refused = ask(&run, "prompts/get", json!({"name": "nit-review-pr"})).await;
        assert!(refused["error"].is_object(), "{refused}");
    }

    #[test]
    fn with_no_review_the_handshake_tools_and_prompts_still_answer_and_a_call_says_why() {
        let ask = |method: &str, params: Value| {
            unreviewed(
                &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
                "1.0.0",
                " (/ isn't a repository)",
            )
            .unwrap()
        };
        let hello = ask("initialize", json!({"protocolVersion": "2025-06-18"}));
        assert_eq!(hello["result"]["serverInfo"]["name"], "nit");
        assert!(hello["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("Call review first"));
        assert_eq!(
            ask("tools/list", json!({}))["result"]["tools"][0]["name"],
            "review"
        );
        assert_eq!(
            ask("prompts/list", json!({}))["result"]["prompts"]
                .as_array()
                .map(Vec::len),
            Some(5)
        );
        let pr_body = ask("prompts/get", json!({"name": "nit-pr-body"}));
        assert!(pr_body["result"]["messages"][0]["content"]["text"]
            .as_str()
            .is_some_and(|t| t.contains("`impact`")));
        let call = ask("tools/call", json!({"name": "impact", "arguments": {}}));
        assert_eq!(call["result"]["isError"], true);
        let text = call["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with(
                "No review is chosen yet (/ isn't a repository). Call review first with a target"
            ),
            "{text}"
        );
        assert!(unreviewed(&json!({"method": "notifications/initialized"}), "1", "").is_none());
    }
}
