//! A review page's plugin routes: what plugins offer, running their commands, and their logs.
//! A run's changes go out on the page's live connection as `plugin` events.

use std::sync::Arc;

use std::fmt::Write as _;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::api::{fail, ok, ApiError, ApiResult};
use super::state::{AppState, Shared};
use nit_app::types::{LiveEvent, PluginRun};
use nit_plugins::{Plugins, Publish};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/plugins", get(list))
        .route("/api/plugins/run", post(run))
        .route("/api/plugins/spans", post(spans))
        .route("/api/plugins/{name}/log", get(log))
        .route("/api/plugins/{name}/on", post(turn_on))
}

fn plugins(s: &AppState) -> Result<Arc<Plugins>, ApiError> {
    s.plugins
        .get()
        .cloned()
        .ok_or_else(|| fail(503, "plugins aren't loaded yet"))
}

/// Each plugin with its commands. A changed spec is read again, which runs Lua: off the
/// request's thread.
async fn list(State(s): State<Shared>) -> ApiResult {
    let plugins = plugins(&s)?;
    let list = tokio::task::spawn_blocking(move || plugins.list())
        .await
        .map_err(|e| fail(500, e.to_string()))?;
    ok(json!({ "plugins": list }))
}

#[derive(Deserialize)]
struct Run {
    command: String,
    /// W3C: the page's span for the run, whose trace the run joins.
    traceparent: Option<String>,
}

/// Starts a command: the run at once, how it goes and ends on the live connection.
async fn run(State(s): State<Shared>, headers: HeaderMap, Json(body): Json<Run>) -> ApiResult {
    let plugins = plugins(&s)?;
    // The header, as tracing tools send it; the body, as the page does.
    let traceparent = headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or(body.traceparent);
    let page = Arc::downgrade(&s);
    let publish: Publish = Arc::new(move |run: &PluginRun| {
        if let Some(s) = page.upgrade() {
            s.publish(&LiveEvent::Plugin { run: run.clone() });
        }
    });
    let run = plugins
        .run(&body.command, &s.id, traceparent.as_deref(), publish)
        .map_err(|e| fail(404, e.0))?;
    ok(json!({ "run": run }))
}

async fn log(State(s): State<Shared>, Path(name): Path<String>) -> ApiResult {
    let lines = plugins(&s)?
        .log_of(&name)
        .ok_or_else(|| fail(404, format!("there's no plugin \"{name}\"")))?;
    ok(json!({ "lines": lines }))
}

/// Turns a plugin that crashed too often back on.
async fn turn_on(State(s): State<Shared>, Path(name): Path<String>) -> ApiResult {
    ok(json!({ "on": plugins(&s)?.turn_on(&name) }))
}

/// A span the page's Effect code finished, as `web/modules/plugins/plugins-service.ts` reports it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageSpan {
    name: String,
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    duration_ms: f64,
    /// It ended in failure: the failure's words.
    failure: Option<String>,
    #[serde(default)]
    attributes: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Spans {
    spans: Vec<PageSpan>,
}

/// The page's spans, printed for `nit --debug` beside the lines of the runs they started; dropped
/// when nobody watches. Says whether anyone does.
async fn spans(State(s): State<Shared>, Json(body): Json<Spans>) -> ApiResult {
    let plugins = plugins(&s)?;
    for span in body.spans.iter().take(SPANS_AT_ONCE) {
        plugins.debug_line(&said(span));
    }
    ok(json!({ "debug": plugins.debugging() }))
}

const SPANS_AT_ONCE: usize = 100;

fn said(span: &PageSpan) -> String {
    let outcome = span
        .failure
        .as_deref()
        .map_or_else(|| "ok".to_string(), |f| format!("failed: {f}"));
    let mut line = format!(
        "span {} · {:.0} ms · {outcome} · trace {} · span {}",
        span.name, span.duration_ms, span.trace_id, span.span_id
    );
    if let Some(parent) = &span.parent_span_id {
        let _ = write!(line, " · parent {parent}");
    }
    for (key, value) in &span.attributes {
        let value = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_string);
        let _ = write!(line, " · {key}={value}");
    }
    // One line each, whatever the page sent.
    line.replace(['\n', '\r'], " ")
}
