//! Opening a link to a page of a repository (`nit://github.com/acme/shop/blob/main/x.ts#L3`,
//! read by `app/forge_link.rs`): the review that shows it, and where in it.
//!
//! A pull request opens in the folder nit last reviewed its repository in, as the Launchpad's
//! Review does. Anything else, and a pull request of a repository you haven't reviewed here,
//! opens in nit's copy of the repository (`nit_repo::copies`): your own folders stay as they are.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use super::launchpad::{reviews, Told};
use super::spec::{self, resolve, specs, Spec};
use super::Daemon;
use crate::app::forge_link::{encoded, ForgeLink, Page};
use crate::server::{self, fail};
use nit_app::progress::{unsaid, Say};
use nit_app::term::{self, explained};
use nit_repo::copies::{Copies, Want};
use nit_repo::git::Remote;

/// The hosts nit copies a repository from with no more than a link: the forges everyone uses,
/// and any whose repositories you have reviewed here. A link can come from any page you visit,
/// and nit doesn't fetch from a host just because a page named it.
const FORGES: [&str; 4] = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];

#[derive(Deserialize)]
pub(super) struct LinkBody {
    /// The link's path on nit's server, with its `#L12` (`/github.com/acme/shop/blob/main/x.ts#L12`).
    link: String,
}

/// Opens the review a link names: its id, and where in it to go (`?open=src/x.ts&line=12`).
pub(super) async fn open_link(
    State(d): State<Arc<Daemon>>,
    Query(told): Query<Told>,
    Json(body): Json<LinkBody>,
) -> Response {
    let Some(link) = ForgeLink::parse(&body.link) else {
        return fail(400, "That isn't a link to a repository.").into_response();
    };
    if told.wants_progress() {
        return server::told(move |say| async move {
            match open(&d, &link, &*say).await {
                Ok((id, at)) => json!({"id": id, "at": at}),
                Err(e) => json!({"error": super::update::reason(&e)}),
            }
            .to_string()
        });
    }
    match open(&d, &link, &unsaid).await {
        Ok((id, at)) => Json(json!({"id": id, "at": at})).into_response(),
        Err(e) => fail(400, super::update::reason(&e)).into_response(),
    }
}

/// The review `link` names, opened: its id, and the query that goes to its file.
async fn open(d: &Daemon, link: &ForgeLink, say: &Say) -> anyhow::Result<(String, String)> {
    let remote = Remote {
        host: link.host.clone(),
        owner: link.owner.clone(),
        name: link.name.clone(),
    };
    let copies = Copies::default();
    let mut at = String::new();
    let (spec, in_copy) = match &link.page {
        Page::Other(kind) => {
            return Err(explained(
                format!("nit doesn't open a repository's {kind}"),
                Some(format!("The link is to {}'s {kind}.", link.repo())),
                "Link to its code, a file, a commit, a comparison or a pull request.",
            ))
        }
        Page::Pull(number) => {
            let number = number.to_string();
            if let Some(clone) = reviewed_in(link) {
                (
                    resolve(&clone, Some(&number), None, None, say).await?,
                    false,
                )
            } else {
                may_copy(link)?;
                let clone = copies.copy(&remote, say).await?;
                (resolve(&clone, Some(&number), None, None, say).await?, true)
            }
        }
        page => {
            may_copy(link)?;
            let want = match page {
                Page::Tree(text) => Want::At(text),
                Page::Blob { at, .. } => Want::At(at),
                Page::Commit(sha) => Want::Commit(sha),
                Page::Compare(text) => Want::Compare(text),
                _ => Want::Repo,
            };
            let shown = copies.show(&remote, &want, say).await?;
            if let (Some(path), Page::Blob { line, .. }) = (&shown.path, page) {
                at = format!("?open={}&line={}", encoded(path), line.unwrap_or(1));
            }
            (Spec::of(shown.root, shown.clone, shown.base), true)
        }
    };
    if in_copy {
        copies.prefetch(&spec.root, &remote, &spec.base).await;
    }
    let open = d.open(spec).await?;
    Ok((open.spec.id, at))
}

/// The clone you last reviewed `link`'s repository in.
fn reviewed_in(link: &ForgeLink) -> Option<PathBuf> {
    let repo = link.repo();
    specs()
        .into_iter()
        .find(|s| reviews(s, &link.host, &repo) && !nit_repo::copies::holds(&s.clone))
        .map(|s| s.clone)
}

/// Whether nit may copy from `link`'s host: one of [`FORGES`], or a host of a repository you have
/// reviewed here.
fn may_copy(link: &ForgeLink) -> anyhow::Result<()> {
    let host = link.host.as_str();
    let known = FORGES.contains(&host) || specs().iter().any(|s| s.host.as_deref() == Some(host));
    if known {
        return Ok(());
    }
    Err(explained(
        format!("nit doesn't copy repositories from {host} yet"),
        Some(format!(
            "A link opens repositories on {} and on the hosts of repositories you have reviewed here.",
            FORGES.join(", ")
        )),
        format!("Clone {} and run nit in it once: its links open after that.", link.repo()),
    ))
}

/// Removes the copies no link has used in a while, and forgets the reviews that were in them.
pub(super) fn tidy() {
    let gone = Copies::default().forget_unused();
    if gone.is_empty() {
        return;
    }
    spec::forget_in(&gone);
    term::log(
        &format!(
            "Removed {} copies of repositories no link opened in a while",
            gone.len()
        ),
        &[],
    );
}
