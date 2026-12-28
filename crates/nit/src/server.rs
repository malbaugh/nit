//! One review's routes, served by
//! the daemon under `/r/<id>/` (`daemon.rs` checks the host, origin and sign-in first).
//!
//! Each file here is one part of the page: `state` is what every request about a review reads,
//! `api` is how a handler answers, and the rest are the handlers, by what the page asks about.

pub mod agent;
mod api;
mod code;
mod conflicts;
mod context;
mod desk;
mod drafts;
mod github;
pub mod intel;
pub(crate) mod languages;
mod learned;
mod live;
pub mod marks;
mod page;
pub mod people;
mod plugins;
mod rating;
mod review;
mod search;
pub(crate) mod security;
pub mod servers;
pub mod settings;
mod shape;
mod sides;
mod state;
#[cfg(test)]
pub(crate) mod typescript;
pub mod watch;

use std::future::Future;
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::Router;

pub use api::{fail, internal, ok, told, ApiError, ApiResult};
pub use code::intel;
pub use page::{asset, boot_script, editor_theme, index, panel};
pub use rating::{kept as kept_rating, rated};
pub use review::{coreview_key, guide_key, read_again};
pub use settings::watch_settings;
pub use shape::{kept as kept_shape, Progress};
pub use state::{AppState, Opened, Parts, Shared};

/// How long an answer takes before the log says so.
const SLOW: Duration = Duration::from_secs(10);

/// Waits for the answer to a question (`path`, without what it asks about), and says in the log
/// when it is slow: once while it is still being worked out, as it may never end, and once it is.
pub async fn timed<T>(path: &str, answer: impl Future<Output = T>) -> T {
    let started = Instant::now();
    let mut answer = std::pin::pin!(answer);
    if let Ok(quick) = tokio::time::timeout(SLOW, &mut answer).await {
        return quick;
    }
    let log = |what: String| nit_app::term::log(&format!("Slow: {path} {what}"), &[]);
    log(format!("has no answer after {} s", SLOW.as_secs()));
    let answer = answer.await;
    log(format!("answered after {} s", started.elapsed().as_secs()));
    answer
}

pub fn router(state: Shared) -> Router {
    let root = state.root.clone();
    routes(state, move || nit_repo::copies::holds(&root))
}

/// [`router`], where `is_copy` says whether the review is in nit's copy of a repository.
fn routes<F>(state: Shared, is_copy: F) -> Router
where
    F: Fn() -> bool + Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/api/review", get(review::review))
        .route("/api/review/parts", get(review::patch_parts))
        .route("/api/viewed-text", get(review::viewed_text))
        .route("/api/file", get(sides::file))
        .route("/api/image", get(sides::image))
        .route("/api/sizes", get(sides::sizes))
        .route("/api/lockfile", get(sides::lockfile))
        .route("/api/image-diff", get(sides::image_diff))
        .route("/api/drafts", put(drafts::save_draft))
        .route("/api/drafts/{id}", delete(drafts::delete_draft))
        .route("/api/drafts/{id}/reply", post(desk::reply))
        .route("/api/drafts/{id}/changes", get(desk::changes))
        .route("/api/desk", get(desk::state))
        .route("/api/boot.js", get(page::boot_js))
        .route("/api/editor-theme", get(page::editor_theme))
        .route("/api/symbols", get(code::symbols))
        .route("/api/files", get(code::files))
        .route("/api/files/all", get(code::all_files))
        .route("/api/commits", get(code::commits))
        .route("/api/commits/sizes", get(code::commit_sizes))
        .route("/api/commits/patch", get(code::commit_patch))
        .route("/api/blame", get(code::blame))
        .route("/api/token-diff", get(code::token_diff))
        .route("/api/impact", get(code::impact))
        .route("/api/rating", get(rating::rating))
        .route("/api/merge", get(code::merge))
        .route("/api/identifiers", get(code::identifiers))
        .route("/api/definition", get(code::definition))
        .route("/api/references", get(code::references))
        .route("/api/hover", get(code::hover))
        .route("/api/package", get(code::package))
        .route("/api/intel/status", get(intel::intel_status))
        .route("/api/introduced", get(intel::introduced_route))
        .route("/api/intel/switch", post(intel::intel_switch))
        .route("/api/intel/install", post(intel::intel_install))
        .route("/api/outside", get(code::outside))
        .route("/api/type-definition", get(code::type_definition))
        .route("/api/implementations", get(code::implementations))
        .route("/api/callers", get(code::callers))
        .route("/api/search", get(code::search))
        .route("/api/search/removed", get(search::search_removed))
        .route("/api/github", get(github::github_state))
        .route("/api/github/review", post(github::github_review))
        .route(
            "/api/github/threads/{id}/resolve",
            post(github::github_resolve),
        )
        .route(
            "/api/learned",
            get(learned::learned).delete(learned::forget),
        )
        .route(
            "/api/context",
            get(context::context).delete(context::forget),
        )
        .route("/api/asks", get(drafts::asks))
        .route("/api/asks/{id}", delete(drafts::delete_ask))
        .route("/api/live", get(live::live))
        .route("/api/open-in-editor", post(settings::open_in_editor))
        .route("/api/reveal", post(settings::reveal))
        .route("/api/viewed", post(review::set_viewed))
        .merge(settings::routes())
        .merge(languages::routes())
        .merge(agent::routes())
        .merge(conflicts::routes())
        .merge(people::routes())
        .merge(plugins::routes())
        .merge(security::routes())
        .merge(writing(is_copy))
        .fallback(get(page::page))
        .with_state(state)
}

/// What changes the folder under review: its files, its git state or its packages. A route that
/// writes goes here, so a review in nit's copy of a repository refuses it.
fn writing<F>(is_copy: F) -> Router<Shared>
where
    F: Fn() -> bool + Clone + Send + Sync + 'static,
{
    let routes = Router::new()
        .route("/api/drafts/{id}/apply", post(drafts::apply_suggestion))
        .route("/api/revert", post(drafts::revert_change))
        .route("/api/packages/install", post(intel::install_packages))
        .merge(agent::writing_routes())
        .merge(conflicts::writing_routes());
    read_only_where(routes, is_copy)
}

/// A review in nit's copy of a repository (`nit_repo::copies`) is for reading: `routes` are
/// refused where `is_copy`, as the copy is moved to the next commit a link names.
fn read_only_where<S, F>(routes: Router<S>, is_copy: F) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    F: Fn() -> bool + Clone + Send + Sync + 'static,
{
    routes.route_layer(middleware::from_fn(move |req: Request, next: Next| {
        let is_copy = is_copy.clone();
        async move {
            if is_copy() {
                return fail(
                    403,
                    "This is nit's copy of the repository, for reading: nothing is written in it. Clone the repository to change it.",
                )
                .into_response();
            }
            next.run(req).await
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use nit_repo::git;
    use tower::ServiceExt;

    /// A repository with `a.txt`, and `out`: a link to a folder beside it, outside it.
    async fn repository(dir: &std::path::Path) -> std::path::PathBuf {
        let root = dir.join("repo");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "secret\n").unwrap();
        std::fs::write(root.join("a.txt"), "a\n").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["config", "user.email", "t@example.com"],
            vec!["config", "user.name", "t"],
            vec!["add", "."],
            vec!["commit", "-qm", "a"],
        ] {
            git::run(&root, args).await;
        }
        root
    }

    async fn status(routes: &Router, request: Request) -> u16 {
        routes
            .clone()
            .oneshot(request)
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    fn get(uri: &str) -> Request {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn a_file_is_read_only_from_inside_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let root = repository(dir.path()).await;
        let routes = router(state::for_tests(&root, dir.path()).await);
        assert_eq!(status(&routes, get("/api/file?path=a.txt")).await, 200);
        for prev in ["out/secret.txt", "../outside/secret.txt", "/etc/hosts"] {
            let asked = get(&format!("/api/file?path=a.txt&prev={prev}"));
            assert_eq!(status(&routes, asked).await, 400, "prev={prev}");
        }
        let asked = get("/api/file?path=out/secret.txt");
        assert_eq!(status(&routes, asked).await, 400);
    }

    #[tokio::test]
    async fn the_base_side_is_read_only_from_inside_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let root = repository(dir.path()).await;
        let routes = router(state::for_tests(&root, dir.path()).await);
        assert_eq!(status(&routes, get("/api/symbols?path=a.txt")).await, 200);
        for prev in ["out/secret.txt", "../outside/secret.txt", "/etc/hosts"] {
            let asked = get(&format!("/api/symbols?path=a.txt&prev={prev}"));
            assert_eq!(status(&routes, asked).await, 400, "symbols prev={prev}");
            let asked = get(&format!("/api/image-diff?path=a.png&prev={prev}.png"));
            assert_eq!(status(&routes, asked).await, 400, "image diff prev={prev}");
        }
    }

    #[tokio::test]
    async fn a_copy_refuses_what_writes_and_only_that() {
        let dir = tempfile::tempdir().unwrap();
        let root = repository(dir.path()).await;
        let routes = routes(state::for_tests(&root, dir.path()).await, || true);
        // One of each kind of route that writes.
        for path in [
            "/api/drafts/x/apply",
            "/api/revert",
            "/api/packages/install",
            "/api/agent/apply",
            "/api/conflicts/resolve",
        ] {
            let asked = Request::post(path).body(Body::empty()).unwrap();
            assert_eq!(status(&routes, asked).await, 403, "{path}");
        }
        assert_eq!(status(&routes, get("/api/file?path=a.txt")).await, 200);
    }
}
