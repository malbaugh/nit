//! nit's tools for an agent (guidelines, a file's diff, search, and what nit knows about the
//! code: definitions, references, callers, types, outlines, the diff by syntax), served over MCP
//! on nit's own server at `/mcp/<token>`, one random token per run. The path names the token and
//! the Authorization header repeats it, so only that run can call its tools, and they stop
//! answering when the run ends. `nit mcp` serves the same tools to any agent, for as long as the
//! review is open.
//!
//! Every answer names places as `path:line`, and every tool that takes a place takes it as
//! `at`: `path`, `path:line` or `path:start-end`, so one answer's places are the next call's
//! input. The options (`detail`, `limit`, `offset`, `scope`, `tests`) mean the same everywhere.

mod checks;
#[cfg(test)]
mod contract;
pub mod defs;
mod diff;
pub mod execute;
pub mod first_turn;
mod impact;
pub mod plan;
mod read;
pub mod serve;
mod source;
mod symbol;
mod text;

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use rmcp::model::Tool;
use serde_json::Value;

use crate::guidelines::Guidelines;
use nit_app::types::SecurityScan;
use nit_code::navigate::{FoundFile, Hits};

/// Where a name is written: the place a question about its declaration, callers or type is
/// asked from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct At {
    pub path: String,
    pub line: u64,
    pub name: String,
    /// The line is in the file as it was before the change.
    pub old: bool,
}

/// A question about the code an agent's tool asks, answered as the page's own request for it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Where the name at a place is declared, through imports.
    Definition(At),
    /// Who calls the function at a place.
    Callers(At),
    /// The type and docs of the name at a place.
    Hover(At),
    /// Every use of a name.
    References { name: String },
    /// A file's declarations; with `old`, those of the file as it was before the change too.
    Symbols { path: String, old: bool },
    /// A changed file's diff by syntax.
    TokenDiff { path: String },
    /// The SQL functions and views a file restates, against their earlier definitions.
    Restated { path: String },
    /// Where code has a pattern's shape: in `lang` when given, in the files `within` names.
    Structural {
        pattern: String,
        lang: Option<String>,
        within: Option<String>,
    },
    /// What the change can break.
    Impact,
}

/// What the tools read: the review's warm file index, its patch, and its reading of the code.
#[async_trait]
pub trait Engine: Send + Sync {
    /// The lines that hold `query`; constraints (`*.ts`, `src/`, `!test/`) go before the text.
    async fn grep(&self, query: &str, regex: bool) -> Result<Hits, String>;
    /// The lines that hold any of `patterns`, each line with the ones it holds.
    async fn multi_grep(
        &self,
        patterns: &[String],
        constraints: Option<&str>,
    ) -> Result<Hits, String>;
    /// Files by a fuzzy name, recently used and changed ones first.
    async fn find(&self, query: &str) -> Result<Vec<FoundFile>, String>;
    /// A code question, answered as the page's own request is.
    async fn intel(self: Arc<Self>, question: Question) -> Result<Value, String>;
    /// The review's patch as it is now.
    async fn patch(&self) -> Arc<String>;
    /// The pull request as the page has it (`GitHubState`): its checks and their annotations.
    async fn github(&self) -> Value;
    /// The errors the change introduces, as the language servers see them (`errors`, `other`,
    /// `unanswered`, `notes`, `cantTell`); null where there are none to ask.
    async fn introduced(&self) -> Value {
        Value::Null
    }
    /// The security scanners' scan of the patch as it is now, waited for while they run; none
    /// where nothing scans.
    async fn security(self: Arc<Self>) -> Option<SecurityScan> {
        None
    }
    /// The branch under review and its base, for saying a review has no changes.
    fn scope(&self) -> (String, String);
    /// The checkout `read` reads.
    fn root(&self) -> &Path;
    /// Adds an agent's comments to the review as drafts the reviewer has to accept, and says what
    /// became of each.
    async fn comment(&self, comments: &[crate::comments::Comment]) -> Result<String, String> {
        let _ = comments;
        Err("this review takes no comments".into())
    }
    /// The reviewer's comments for the agent to work through ([`crate::desk::brief`]); with
    /// `wait`, waits a while for one when none is open.
    async fn open_comments(&self, wait: bool) -> Result<String, String> {
        let _ = wait;
        Err("this review has no comments for you".into())
    }
    /// The agent's answer to the comment `id`.
    async fn reply(&self, id: &str, body: &str) -> Result<String, String> {
        let _ = (id, body);
        Err("this review has no comments for you".into())
    }
    /// What an answer rests on besides its input and the run's patch: the base the patch is
    /// against, the language servers that answer (a server's answer differs from nit's own
    /// reading), and nit's version. `None` where answers aren't kept ([`Self::remember`]).
    async fn reading(&self) -> Option<String> {
        None
    }
    /// An answer kept under `key` by [`Self::remember`]: one an earlier call gave from the same
    /// code, read the same way.
    async fn recall(&self, key: &str) -> Option<Value> {
        let _ = key;
        None
    }
    /// Keeps a whole answer, `{data, text}`, under `key`, which names everything it rests on.
    async fn remember(&self, key: &str, answer: Value) {
        let _ = (key, answer);
    }
    /// A program `execute` ran: what it called and how it ended, for the reviewer to look back on.
    async fn executed(&self, run: &execute::Executed) {
        let _ = run;
    }
}

/// What one run's tools read.
pub enum Toolset {
    /// `nit mcp`'s, which outlive any one patch: they read the patch as it is now, choose their
    /// review and serve the skills.
    Standing,
    /// A co-review's, a question's or applying comments': the patch the run was given, and the
    /// guidelines `guideline` serves.
    Review {
        patch: Arc<String>,
        guidelines: Guidelines,
    },
    /// The reading guide's: only `diff`, of the patch it was given.
    Guide { patch: Arc<String> },
}

/// Which tools a run is served, as a tool's definition names them ([`defs::Def::on`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Standing,
    Review,
    Guide,
}

impl Toolset {
    fn run(&self) -> Run {
        match self {
            Self::Standing => Run::Standing,
            Self::Review { .. } => Run::Review,
            Self::Guide { .. } => Run::Guide,
        }
    }

    /// Whether these are the standing tools, which choose their review and serve the skills.
    fn is_standing(&self) -> bool {
        matches!(self, Self::Standing)
    }

    /// The tools this run offers, in [`defs::DEFS`]' order: `execute` only while code mode is on.
    fn surface(&self) -> impl Iterator<Item = &'static defs::Def> {
        let run = self.run();
        let code_mode = nit_app::conf::file::ConfigFile::shared()
            .get()
            .config
            .ai
            .code_mode;
        defs::DEFS
            .iter()
            .filter(move |d| d.on.contains(&run))
            .filter(move |d| code_mode || d.tool != defs::Tool::Execute)
    }

    /// The tool a call names: one this run serves, or `review`, which `nit mcp` answers and is
    /// told so wherever it is called.
    fn answers(&self, name: &str) -> Option<&'static defs::Def> {
        defs::named(name)
            .filter(|d| d.tool == defs::Tool::Review || self.surface().any(|s| s.name == d.name))
    }

    /// The names of the tools [`Self::tools`] lists, for an agent's allow list: a name it isn't
    /// served is no use, and one it is served but isn't allowed is refused at every call.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.surface().map(|d| d.name.to_owned()).collect()
    }

    /// The list a client gets: the same, call after call.
    fn tools(&self) -> Vec<Tool> {
        self.surface().map(defs::tool).collect()
    }

    /// The patch the run was given; the standing tools read it as it is now.
    async fn patch(&self, engine: &dyn Engine) -> Arc<String> {
        match self {
            Self::Review { patch, .. } | Self::Guide { patch } => Arc::clone(patch),
            Self::Standing => engine.patch().await,
        }
    }

    fn guidelines(&self) -> Option<&Guidelines> {
        match self {
            Self::Review { guidelines, .. } => Some(guidelines),
            Self::Standing | Self::Guide { .. } => None,
        }
    }
}

/// A test engine with canned answers, for the tools' tests.
#[cfg(test)]
pub(crate) mod canned {
    use super::*;
    use serde_json::json;

    pub(crate) struct Canned;

    #[async_trait]
    impl Engine for Canned {
        async fn intel(self: Arc<Self>, question: Question) -> Result<Value, String> {
            // The question as the line's text, for the tests to see what was asked.
            let asked = match question {
                Question::Impact => String::new(),
                _ => format!("{question:?}"),
            };
            let changed = matches!(question, Question::References { .. });
            let place = json!([{"path": "src/a.rs", "line": 7, "changed": changed, "text": asked}]);
            Ok(match question {
                Question::References { .. } => {
                    json!({"changed": place, "untouched": [], "text": []})
                }
                Question::Callers(_) => json!({"results": [], "note": "needs a language server",
                    "intelNote": "TypeScript server is loading this project for the agent, so this is nit's own reading."}),
                Question::Symbols { .. } => {
                    json!({"new": [{"name": "run", "kind": "function", "line": 3, "endLine": 9}]})
                }
                Question::Restated { .. } => json!([]),
                Question::TokenDiff { .. } => {
                    json!({"noise": [[null, "layout"], ["layout"]], "moves": [{"old": [1, 4], "new": [20, 23]}],
                        "additions": {"10": [[15, 1], [17, 3]]}, "deletions": {}})
                }
                Question::Impact => {
                    json!({"symbols": [{"name": "run", "kind": "function", "path": "src/a.rs", "line": 3, "removed": true, "uses": 1, "files": 1, "places": place}],
                        "quiet": [{"name": "helper", "path": "src/b.rs", "line": 9, "removed": false}]})
                }
                _ => json!({"results": place, "source": "lsp"}),
            })
        }
        async fn patch(&self) -> Arc<String> {
            Arc::new(
                ["diff --git a/now.rs b/now.rs\n--- a/now.rs\n+++ b/now.rs\n@@ -1 +1 @@\n-a\n+b\n",
                "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,3 +10,3 @@\n-    pay(amount)\n+    pay(amount * 100)\n x\n-f(a,b)\n+f(a, b)\n@@ -30 +30,2 @@\n-g(1)\n+g(\n+1)\n"]
                    .concat(),
            )
        }
        async fn grep(&self, query: &str, regex: bool) -> Result<Hits, String> {
            // What was asked as the line's text, for the tests to see it.
            Ok(Hits {
                hits: vec![nit_code::navigate::Hit {
                    path: "src/a.rs".into(),
                    line: 1,
                    text: format!("grep {query} {regex}"),
                    definition: false,
                    holds: Vec::new(),
                }],
                ..Hits::default()
            })
        }
        async fn github(&self) -> Value {
            json!({"status": "ready",
                "checks": [
                    {"name": "Lint", "state": "failure", "url": "https://github.com/o/r/actions/runs/9/job/123", "summary": "2 errors"},
                    {"name": "Build", "state": "pending", "url": null, "summary": null},
                    {"name": "Types", "state": "success", "url": null, "summary": null},
                ],
                "annotations": [{"id": "Lint:0", "check": "Lint", "path": "src/a.ts", "start": 526, "end": 526,
                    "level": "failure", "title": "no-raw-rounding", "message": "Use round from @shop/utils\nmore"}]})
        }
        fn scope(&self) -> (String, String) {
            ("feature".into(), "main".into())
        }
        async fn multi_grep(
            &self,
            patterns: &[String],
            constraints: Option<&str>,
        ) -> Result<Hits, String> {
            Ok(Hits {
                hits: vec![nit_code::navigate::Hit {
                    path: "src/a.rs".into(),
                    line: 1,
                    text: format!("multi {} {constraints:?}", patterns.join("|")),
                    definition: false,
                    holds: patterns.to_vec(),
                }],
                ..Hits::default()
            })
        }
        async fn find(&self, query: &str) -> Result<Vec<FoundFile>, String> {
            Ok(vec![FoundFile {
                path: format!("find {query}"),
                status: "clean".into(),
            }])
        }
        fn root(&self) -> &Path {
            Path::new("/nonexistent")
        }
    }
}
