//! The errors a server reports for files, pushed or pulled, and the progress it reports.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lsp_types as lsp;
use lsp_types::request as req;
use serde_json::Value;

use crate::code_intel::Answer;

use crate::{lock, Lsp, Running, DEADLINE};

/// What the server's own requests and notifications change.
#[derive(Default)]
pub(super) struct Heard {
    /// Progress tokens begun and not yet ended: the server is busy loading.
    pub(super) working: HashSet<String>,
    /// How many progresses have begun: one that began and ended during a question still counts.
    pub(super) begun: u64,
    /// The errors it last published for each file: the document version they are for, when
    /// they came, and the errors.
    pub(super) diagnostics:
        HashMap<lsp::Url, (Option<i32>, std::time::Instant, Vec<lsp::Diagnostic>)>,
    /// Told each time errors are published.
    published: Arc<tokio::sync::Notify>,
}

/// An error a language server reports in a file of the checkout. Lines are 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub line: u32,
    pub message: String,
    /// The server's code for it (TypeScript's `2307` for a module it can't find).
    pub code: Option<String>,
}

/// The errors in the files asked about, and the files the server said nothing on in time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    pub errors: Vec<Problem>,
    pub unanswered: Vec<String>,
    /// What the server said when it couldn't answer, the first time.
    pub failed: Option<String>,
}

/// The errors heard for the files waited on; a file with none heard since it was asked about
/// (or, unchanged and open already, ever) is unanswered.
pub(super) fn problems(
    heard: &Heard,
    waiting: &[(String, lsp::Url, bool)],
    asked: std::time::Instant,
) -> Problems {
    let mut out = Problems::default();
    for (rel, uri, fresh) in waiting {
        let Some((_, _, found)) = heard
            .diagnostics
            .get(uri)
            .filter(|(_, at, _)| *fresh || *at >= asked)
        else {
            out.unanswered.push(rel.clone());
            continue;
        };
        out.errors.extend(errors_of(rel, found));
    }
    out
}

/// `textDocument/diagnostic` with only the document: lsp-types sends its unset fields as null,
/// which TypeScript 7's server refuses.
pub(super) enum PullDiagnostics {}

impl req::Request for PullDiagnostics {
    type Params = Value;
    type Result = lsp::DocumentDiagnosticReportResult;
    const METHOD: &'static str = "textDocument/diagnostic";
}

/// The errors among a file's diagnostics, as nit keeps them.
pub(super) fn errors_of(rel: &str, found: &[lsp::Diagnostic]) -> Vec<Problem> {
    found
        .iter()
        .filter(|d| d.severity == Some(lsp::DiagnosticSeverity::ERROR))
        .map(|d| Problem {
            path: rel.to_owned(),
            line: d.range.start.line + 1,
            message: d.message.clone(),
            code: d.code.as_ref().map(|c| match c {
                lsp::NumberOrString::Number(n) => n.to_string(),
                lsp::NumberOrString::String(s) => s.clone(),
            }),
        })
        .collect()
}

/// Errors the server published for a file, replacing the ones before.
pub(super) fn published(heard: &Mutex<Heard>, p: lsp::PublishDiagnosticsParams) {
    let mut now = lock(heard);
    let at = std::time::Instant::now();
    now.diagnostics
        .insert(p.uri, (p.version, at, p.diagnostics));
    now.published.notify_waiters();
}

/// A progress the server reports: a begun one is loading until it ends.
pub(super) fn progress(heard: &Mutex<Heard>, p: lsp::ProgressParams) {
    let token = match p.token {
        lsp::NumberOrString::Number(n) => n.to_string(),
        lsp::NumberOrString::String(s) => s,
    };
    let lsp::ProgressParamsValue::WorkDone(work) = p.value;
    let mut now = lock(heard);
    match work {
        lsp::WorkDoneProgress::Begin(_) => {
            now.working.insert(token);
            now.begun += 1;
        }
        lsp::WorkDoneProgress::End(_) => {
            now.working.remove(&token);
        }
        lsp::WorkDoneProgress::Report(_) => {}
    }
}

impl Lsp {
    /// The errors the server finds in `rels`, files of the checkout it serves: each is opened
    /// (or told its text changed) and its errors waited for, for at most `within` in all. A file
    /// it says nothing on in time is `unanswered`, never taken as clean.
    ///
    /// # Errors
    /// `NotReady` while it loads the project; `Unavailable` when there is no server.
    pub async fn diagnostics(&self, rels: &[String], within: Duration) -> Answer<Problems> {
        let server = match self.server(DEADLINE).await {
            Ok(server) => server,
            Err(unanswered) => return Answer::from(Err(unanswered)),
        };
        if server.loading().0 {
            return Answer::NotReady;
        }
        let asked = std::time::Instant::now();
        // A server that answers for a file when asked: asked, one file at a time.
        if server.capabilities.diagnostic_provider.is_some() {
            return Answer::Found(self.pulled(&server, rels, asked + within).await);
        }
        let mut waiting = Vec::new();
        for rel in rels.iter().filter(|r| self.serves(r)) {
            let before = self.version_of(&server, rel);
            let Some((uri, _)) = self.sync(&server, rel) else {
                continue;
            };
            // Unchanged and open already: its last errors are its own.
            let fresh = before.is_some() && before == self.version_of(&server, rel);
            waiting.push((rel.clone(), uri, fresh));
        }
        let deadline = tokio::time::Instant::from_std(asked + within);
        let told = Arc::clone(&lock(&server.heard).published);
        loop {
            // Listening before looking: errors published in between still wake it.
            let mut next = std::pin::pin!(told.notified());
            next.as_mut().enable();
            let found = problems(&lock(&server.heard), &waiting, asked);
            if found.unanswered.is_empty() {
                return Answer::Found(found);
            }
            if tokio::time::timeout_at(deadline, next).await.is_err() {
                return Answer::Found(problems(&lock(&server.heard), &waiting, asked));
            }
        }
    }

    /// The errors in `rels` asked of a server one file at a time (`textDocument/diagnostic`),
    /// until `deadline`; the files not reached by then are unanswered.
    pub(super) async fn pulled(
        &self,
        server: &Running,
        rels: &[String],
        deadline: std::time::Instant,
    ) -> Problems {
        let mut out = Problems::default();
        for rel in rels.iter().filter(|r| self.serves(r)) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let Some((uri, _)) = self.sync(server, rel).filter(|_| !left.is_zero()) else {
                out.unanswered.push(rel.clone());
                continue;
            };
            let params = serde_json::json!({"textDocument": {"uri": uri}});
            match server.ask::<PullDiagnostics>(params, left).await {
                Ok(lsp::DocumentDiagnosticReportResult::Report(
                    lsp::DocumentDiagnosticReport::Full(full),
                )) => {
                    out.errors
                        .extend(errors_of(rel, &full.full_document_diagnostic_report.items));
                }
                Ok(_) => out.unanswered.push(rel.clone()),
                Err(why) => {
                    out.failed.get_or_insert(why.to_string());
                    out.unanswered.push(rel.clone());
                }
            }
        }
        out
    }
}
