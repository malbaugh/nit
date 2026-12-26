//! How a handler answers and reads its request: the page's error shape, and the checks on what
//! it sends.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Query;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use nit_app::progress::Say;
use nit_app::term;

/// An error as the page reads it: `{ "error": message }` with a status.
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

#[must_use]
pub fn fail(status: u16, message: impl Into<String>) -> ApiError {
    ApiError(
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        message.into(),
    )
}

pub type ApiResult = Result<Response, ApiError>;

/// Every handler answers through `ApiResult`, so a plain answer is wrapped too.
#[allow(clippy::unnecessary_wraps)]
pub fn ok(value: impl serde::Serialize) -> ApiResult {
    Ok(Json(value).into_response())
}

/// An answer that takes a while, told as it is made: each step as it starts and ends, then `work`'s
/// own answer, one JSON line each. The work goes on if the page leaves.
pub fn told<F, Fut>(work: F) -> Response
where
    F: FnOnce(Arc<Say>) -> Fut + Send + 'static,
    Fut: Future<Output = String> + Send,
{
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        // The page went away: nobody to tell.
        let steps = tx.clone();
        let say: Arc<Say> = Arc::new(move |step| {
            let _ = steps.send(format!("{step}\n"));
        });
        let _ = tx.send(work(say).await + "\n");
    });
    let lines = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|line| (Ok::<_, std::convert::Infallible>(line), rx))
    });
    (
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        Body::from_stream(lines),
    )
        .into_response()
}

/// Something went wrong in nit itself: logged where nit runs, never sent to the page.
pub fn internal(e: impl std::fmt::Display) -> ApiError {
    term::error(&anyhow::anyhow!("{e}"));
    fail(
        500,
        "Something went wrong in nit. Details are in the terminal where it's running.",
    )
}

pub(super) type Q = Query<HashMap<String, String>>;

pub(super) fn q<'a>(query: &'a HashMap<String, String>, key: &str) -> &'a str {
    query.get(key).map_or("", String::as_str)
}

pub(super) fn valid_node_id(id: &str) -> bool {
    (1..=200).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '=' | '-'))
}

pub(super) fn valid_name(name: &str) -> bool {
    (1..=200).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}
