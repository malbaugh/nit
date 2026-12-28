//! What co-review has learned from what the reviewer did with its proposals in this repository,
//! for Settings to show and forget. It stays in nit's store on this machine.

use axum::extract::State;
use axum::Json;
use nit_ai::learned::Learned;
use nit_app::store::FindingGroup;
use nit_app::types::now_ms;
use serde_json::{json, Value};

use super::api::{fail, internal, ok, ApiResult};
use super::state::{AppState, Shared};

/// What outcomes are remembered by: the repository as config.toml names it, else its path, so
/// every branch and worktree of one repository learns together.
pub(super) fn repo_key(s: &AppState) -> String {
    s.repo.clone()
}

/// What this repository's outcomes teach now: what Settings shows, and the text the co-review
/// prompt carries.
pub(super) fn learned_now(s: &AppState) -> Result<Learned, nit_app::store::StoreError> {
    let all = s.store.outcomes(&repo_key(s))?;
    Ok(nit_ai::learned::learned(&all, now_ms()))
}

pub(super) async fn learned(State(s): State<Shared>) -> ApiResult {
    ok(learned_now(&s).map_err(internal)?)
}

/// Forgets what was learned: of one group of findings when `{group}` names it, else all of it.
pub(super) async fn forget(State(s): State<Shared>, body: Option<Json<Value>>) -> ApiResult {
    let repo = repo_key(&s);
    match body
        .map(|Json(b)| b["group"].clone())
        .filter(|g| !g.is_null())
    {
        Some(group) => {
            let group: FindingGroup =
                serde_json::from_value(group).map_err(|_| fail(400, "invalid group"))?;
            s.store.forget_dismissals(&repo, &group).map_err(internal)?;
        }
        None => s.store.forget_outcomes(&repo).map_err(internal)?,
    }
    ok(json!({"ok": true}))
}
