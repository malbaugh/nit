//! The daemon's own routes and its guard: every request is checked for its host, origin and
//! sign-in here, then handed to the Launchpad or to the review it names.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::{launchpad, license, notify, services_menu, update, Daemon, LINK_TTL};
use crate::app::forge_link::ForgeLink;
use crate::app::hosts;
use crate::server::{self, fail};
use crate::this_nit::address;
use nit_app::error::NitError;
use nit_app::sync::lock;
use nit_app::text::escape_markup;

pub(super) fn router(d: Arc<Daemon>) -> Router {
    Router::new()
        .route("/", get(launchpad::launchpad_page))
        .route("/settings", get(launchpad::launchpad_page))
        // The menu bar icon's panel (`menubar.rs`): a small page of its own.
        .route("/menubar", get(launchpad::panel_page))
        // The settings before first paint, for the dev server's page (`vite.config.ts`).
        .route(
            "/api/boot.js",
            get(|State(d): State<Arc<Daemon>>| async move {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    server::boot_script(&d.settings),
                )
            }),
        )
        .route("/api/editor-theme", get(server::editor_theme))
        .merge(super::settings::routes())
        .route("/auth/{token}", get(auth))
        .route("/api/launchpad", get(launchpad::launchpad))
        .route("/api/launchpad/waiting", get(launchpad::waiting))
        .route("/api/launchpad/{id}/map", get(launchpad::review_map))
        .route(
            "/api/launchpad/{id}/archive",
            post(launchpad::archive_review),
        )
        .route("/api/launchpad/{id}/read", post(launchpad::read_review))
        .route("/api/open", post(launchpad::open_here))
        .route("/api/open/ahead", post(launchpad::open_ahead))
        .route("/api/open-link", post(super::links::open_link))
        .route("/api/update", post(update::update_now))
        .route("/api/about", get(update::about))
        .route("/api/log", get(update::log_tail))
        .route("/api/changes", get(changes_here))
        .route("/api/changes/seen", post(changes_seen))
        .route("/api/changes/{version}", get(changes_of))
        .route("/api/focus", post(focus))
        .route("/api/notifications", get(notify::status))
        .route("/api/notifications/ask", post(notify::ask))
        .route("/api/notifications/test", post(notify::test))
        .route("/api/notifications/system", post(notify::system_settings))
        .route("/api/services-menu", get(services_menu::status))
        .route(
            "/api/services-menu/shortcut",
            post(services_menu::use_shortcut),
        )
        .route(
            "/api/services-menu/system",
            post(services_menu::system_settings),
        )
        .route("/api/service", post(update::login_service))
        .route("/api/service/declined", post(update::login_declined))
        .route("/r/{id}/api/refresh", post(launchpad::refresh_review))
        .route("/r/{id}/api/open", post(launchpad::open_other))
        .route("/r/{id}/api/bases", get(launchpad::bases))
        .route("/r/{id}/api/base", post(launchpad::change_base))
        .route("/api/license", get(license::license_status))
        .route("/api/license/activate", post(license::license_activate))
        .route("/api/license/deactivate", post(license::license_deactivate))
        .fallback(dispatch)
        .layer(middleware::from_fn_with_state(Arc::clone(&d), guard))
        .with_state(d)
}

/// A page says whether it is the window in front (`{"focused": …}`): nit never notifies about
/// what you are looking at.
async fn focus(State(d): State<Arc<Daemon>>, Json(body): Json<serde_json::Value>) -> Response {
    d.notifier.set_focused(body["focused"] == true);
    Json(json!({"ok": true})).into_response()
}

/// An agent's tools at `/r/<id>/mcp/<token>`: the job's token is its key, not the cookie.
fn agent_path(path: &str) -> bool {
    path.strip_prefix("/r/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(_, tail)| tail.starts_with("mcp/"))
}

/// Refuses requests that did not name this server as their host (DNS rebinding), came from
/// another site, posted something other than JSON, or come from a browser nit hasn't signed in.
/// An agent's `/mcp/` is checked for its host only, and answered only in a review that is open.
/// Only a request that gets through counts as the daemon being asked something.
async fn guard(State(d): State<Arc<Daemon>>, req: Request, next: Next) -> Response {
    let allowed = [
        format!("{}:{}", hosts::NAME, d.port),
        format!("127.0.0.1:{}", d.port),
        format!("localhost:{}", d.port),
    ];
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if !allowed.iter().any(|a| a == host) {
        return fail(403, "bad host").into_response();
    }
    let path = req.uri().path();
    if agent_path(path) {
        return next.run(req).await;
    }
    // A page opened at another of nit's names goes on at the one nit signs browsers in at: one
    // cookie, one sign-in. The page's own requests from a tab opened there before still work.
    let page = req.method() == Method::GET
        && !path.contains("/api/")
        && !path.starts_with("/assets/")
        && !headers.contains_key(header::UPGRADE);
    if page && host != format!("{}:{}", hosts::host(), d.port) {
        let tail = req.uri().path_and_query().map_or(path, |p| p.as_str());
        // A browser signed in here stays signed in there: the link does it.
        return if d.signed_in(headers) {
            moved(&d.link(tail))
        } else {
            moved(&format!("{}{tail}", address(d.port)))
        };
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|h| h.to_str().ok()) {
        if !allowed.iter().any(|a| origin == format!("http://{a}")) {
            return fail(403, "bad origin").into_response();
        }
    }
    // A GET sent from another page carries no origin, and at `localhost` every local server's
    // page is the same site, so the cookie goes with it: nit's API answers its own pages only.
    if path.contains("/api/") && !from_this_site(headers) {
        return fail(403, "bad origin").into_response();
    }
    let json_body = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|t| t.starts_with("application/json"));
    // Reading changes nothing: a HEAD (the size of a picture, `ImageDiff.tsx`) goes as a GET does.
    if !matches!(*req.method(), Method::GET | Method::HEAD) && !json_body {
        return fail(415, "expected JSON").into_response();
    }
    let open = path.starts_with("/auth/") || path.starts_with("/assets/");
    if !open && !d.signed_in(headers) {
        return signed_out(
            path.contains("/api/"),
            "This browser isn't signed in to nit",
        );
    }
    *lock(&d.last_request) = Instant::now();
    if page {
        update::page_opened(&d);
    }
    next.run(req).await
}

/// Whether the browser says the request came from nit's own page (`same-origin`) or from no
/// page at all (`none`: typed, or a bookmark). A client that doesn't say is not a browser.
fn from_this_site(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get("sec-fetch-site")
        .is_none_or(|v| v == "same-origin" || v == "none")
}

/// A page at an address nit used before, sent on to `to`. The cookie it had there is taken
/// back: at `localhost` it went to every server on this machine, whatever its port.
fn moved(to: &str) -> Response {
    let gone = "nit=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0";
    ([(header::SET_COOKIE, gone)], Redirect::temporary(to)).into_response()
}

const SIGN_IN: &str =
    "Run nit in the repository you want to review: it opens a link that signs this browser in.";

/// What a browser without the cookie gets: a line for the page's requests, a page for a person.
fn signed_out(api: bool, title: &str) -> Response {
    if api {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": format!("{title}. {SIGN_IN}")})),
        )
            .into_response();
    }
    let sign_in = escape_markup(SIGN_IN).replace("nit in", "<code>nit</code> in");
    message_page(StatusCode::UNAUTHORIZED, title, &[sign_in])
}

/// Phosphor's sign-in icon, regular weight, for the page drawn before nit's own can load.
const SIGN_IN_ICON: &str = "M141.66,133.66l-40,40a8,8,0,0,1-11.32-11.32L116.69,136H24a8,8,0,0,1,0-16h92.69L90.34,93.66a8,8,0,0,1,11.32-11.32l40,40A8,8,0,0,1,141.66,133.66ZM200,32H136a8,8,0,0,0,0,16h56V208H136a8,8,0,0,0,0,16h64a8,8,0,0,0,8-8V40A8,8,0,0,0,200,32Z";

/// nit's own colours and type (web/styles/tokens.css), dark and light, for a page drawn without them.
const MESSAGE_STYLE: &str = "\
:root{color-scheme:dark;--page:oklch(.209 .004 264.5);--surface:oklch(.26 .006 271.2);--ink:oklch(.964 .002 247.8);\
--ink-2:oklch(.77 .008 260.7);--ink-3:oklch(.63 .01 264.5);--line:oklch(1 0 0/.09);--inset:oklch(1 0 0/.06)}\
@media (prefers-color-scheme:light){:root{color-scheme:light;--page:oklch(.985 .001 286.4);--surface:oklch(1 0 0);\
--ink:oklch(.247 .006 258.4);--ink-2:oklch(.45 .01 264.5);--ink-3:oklch(.55 .009 264.5);--line:oklch(0 0 0/.09);\
--inset:oklch(0 0 0/.045)}}\
*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:grid;place-items:center;padding:24px;background:var(--page);color:var(--ink);\
font:13px/1.5 \"Inter Variable\",ui-sans-serif,system-ui,sans-serif;-webkit-font-smoothing:antialiased}\
main{width:min(400px,100%);padding:28px 28px 24px;border-radius:8px;background:var(--surface);box-shadow:0 0 0 1px var(--line),0 8px 24px oklch(0 0 0/.12);\
display:flex;flex-direction:column;align-items:center;text-align:center}\
.icon{display:grid;place-items:center;width:44px;height:44px;margin-bottom:14px;border-radius:8px;background:var(--inset);color:var(--ink-2)}\
h1{margin:0 0 6px;font-size:15px;font-weight:600;letter-spacing:-.005em}\
p{margin:0;color:var(--ink-2);text-wrap:pretty}p+p{margin-top:4px;color:var(--ink-3)}\
code{font:12px ui-monospace,\"SF Mono\",Menlo,monospace;padding:1px 5px;border-radius:4px;background:var(--inset);color:var(--ink)}\
";

/// A page with one message for a browser that can't have nit's own page: its title, then
/// paragraphs already escaped.
fn message_page(status: StatusCode, title: &str, paragraphs: &[String]) -> Response {
    let body = paragraphs.iter().fold(String::new(), |mut body, p| {
        let _ = write!(body, "<p>{p}</p>");
        body
    });
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>nit</title><meta name=viewport content='width=device-width'>\
<style>{MESSAGE_STYLE}</style><main><span class=icon><svg aria-hidden=true width=22 height=22 viewBox='0 0 256 256' fill=currentColor><path d='{SIGN_IN_ICON}'/></svg></span>\
<h1>{}</h1>{body}</main>",
        escape_markup(title)
    );
    (status, Html(page)).into_response()
}

/// Where a sign-in link goes on to: `to` when it is a path on this server, else `/`. A browser
/// drops tabs and line breaks from an address before it reads it, so `/<tab>/elsewhere.example`
/// is `//elsewhere.example`, another site: a path with any control character is not one.
fn on_this_server(to: Option<&str>) -> &str {
    to.filter(|t| {
        t.starts_with('/')
            && !t.starts_with("//")
            && !t.contains('\\')
            && !t.chars().any(char::is_control)
    })
    .unwrap_or("/")
}

/// A sign-in link: spends its token, gives the browser the cookie, and goes on to the review.
pub(super) async fn auth(
    State(d): State<Arc<Daemon>>,
    UrlPath(token): UrlPath<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: axum::http::HeaderMap,
) -> Response {
    let fresh = lock(&d.links)
        .remove(&token)
        .is_some_and(|at| at.elapsed() < LINK_TTL);
    let to = on_this_server(query.get("to").map(String::as_str)).to_owned();
    if !fresh {
        // A link used before: a browser it already signed in just goes on.
        if d.signed_in(&headers) {
            return Redirect::to(&to).into_response();
        }
        return signed_out(false, "That link was used already, or is too old");
    }
    let cookie = format!(
        "nit={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000",
        d.secret
    );
    ([(header::SET_COOKIE, cookie)], Redirect::to(&to)).into_response()
}

/// `/r/<id>/…` goes to that review's own routes, opening it again if it was closed. Anything else
/// is one of the page's files. An agent's `/mcp/` never opens one: its token is checked by the
/// review, and a job's review is open while the job runs.
async fn dispatch(State(d): State<Arc<Daemon>>, mut req: Request) -> Response {
    let path = req.uri().path().to_owned();
    let Some(rest) = path.strip_prefix("/r/") else {
        // A link to a page of a repository (`nit://github.com/acme/shop/pull/7`): the page that
        // opens it, at the one address for it.
        if let Some(link) = ForgeLink::parse(&path) {
            let at = link.path();
            return if at == path {
                server::index(&d.settings).into_response()
            } else {
                Redirect::permanent(&at).into_response()
            };
        }
        return server::asset(&path).into_response();
    };
    let query = req.uri().query().map_or_default(|q| format!("?{q}"));
    let Some((id, tail)) = rest.split_once('/') else {
        // The page's own requests are relative to the review's folder.
        return Redirect::permanent(&format!("/r/{rest}/{query}")).into_response();
    };
    let found = if tail.starts_with("mcp/") {
        lock(&d.reviews).get(id).cloned().map(Ok)
    } else {
        d.review(id).await
    };
    let open = match found {
        None => return not_found(tail.starts_with("api/") || tail.starts_with("mcp/")),
        Some(Err(e)) => {
            // A tab opened on it gets nit's own page, which asks for the review and says why it
            // can't be read in its window, with the way back to all reviews.
            if !tail.starts_with("api/") {
                return if tail.is_empty() {
                    server::index(&d.settings).into_response()
                } else {
                    server::asset(&format!("/{tail}")).into_response()
                };
            }
            let title = super::cannot_open(&e);
            let said = e.downcast_ref::<NitError>().map_or_else(
                || title.clone(),
                |n| {
                    [Some(format!("{title}.")), n.detail.clone(), n.hint.clone()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" ")
                },
            );
            return fail(410, said).into_response();
        }
        Some(Ok(open)) => open,
    };
    *lock(&open.state.last_used) = Instant::now();
    let Ok(uri) = format!("/{tail}{query}").parse() else {
        return fail(400, "bad path").into_response();
    };
    *req.uri_mut() = uri;
    let asked = format!("/{tail}");
    match server::timed(&asked, open.router.oneshot(req)).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

fn not_found(api: bool) -> Response {
    if api {
        return super::no_such_review().into_response();
    }
    // A redirect, not a 404 that names somewhere: a browser only follows the first.
    Redirect::to("/").into_response()
}

/// What a release brings (`app::changes`): this nit's notes, or a newer release's from its
/// downloads, as `CHANGES.md`.
async fn changes_of(UrlPath(version): UrlPath<String>) -> Response {
    match crate::app::changes::of_release(&version).await {
        Ok(text) => Json(json!({ "version": version, "text": text })).into_response(),
        Err(reason) => fail(502, reason).into_response(),
    }
}

/// This nit's notes, and every release's before it.
async fn changes_here() -> Json<Value> {
    use crate::{app::changes::CHANGES, this_nit::VERSION};
    Json(json!({ "version": VERSION, "text": CHANGES }))
}

/// The notes up to this nit have been shown: they aren't offered again until the next update.
async fn changes_seen(State(d): State<Arc<Daemon>>) -> Response {
    match crate::app::changes::seen(&d.settings) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => fail(500, format!("Couldn't keep that the notes were read: {e}")).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_agents_tools_skip_the_sign_in() {
        assert!(agent_path("/r/abc/mcp/token"));
        assert!(!agent_path("/r/abc/api/review"));
        assert!(!agent_path("/mcp/token"));
        assert!(!agent_path("/r/mcp/x"));
    }

    #[test]
    fn only_nits_own_pages_reach_its_api() {
        let with = |site: &str| {
            let mut h = axum::http::HeaderMap::new();
            h.insert("sec-fetch-site", site.parse().unwrap());
            from_this_site(&h)
        };
        assert!(with("same-origin"));
        assert!(with("none"));
        assert!(!with("same-site"), "another server at localhost");
        assert!(!with("cross-site"));
        assert!(
            from_this_site(&axum::http::HeaderMap::new()),
            "not a browser"
        );
    }

    #[test]
    fn a_sign_in_link_goes_on_only_to_this_server() {
        assert_eq!(on_this_server(Some("/r/abc/")), "/r/abc/");
        assert_eq!(
            on_this_server(Some("/r/abc/?file=a.ts")),
            "/r/abc/?file=a.ts"
        );
        for elsewhere in [
            "//evil.example",
            "/\\evil.example",
            "https://evil.example",
            "/\t/evil.example",
            "/\n/evil.example",
            "",
        ] {
            assert_eq!(on_this_server(Some(elsewhere)), "/", "{elsewhere:?}");
        }
        assert_eq!(on_this_server(None), "/");
    }

    #[test]
    fn a_page_at_an_older_address_moves_on_and_gives_its_cookie_back() {
        let page = moved("http://nit.localhost:5486/r/abc/");
        assert!(page.status().is_redirection(), "{}", page.status());
        assert_eq!(
            page.headers()[header::LOCATION],
            "http://nit.localhost:5486/r/abc/"
        );
        let cookie = page.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(
            cookie.starts_with("nit=;") && cookie.contains("Max-Age=0"),
            "{cookie}"
        );
    }

    #[test]
    fn a_review_that_is_gone_sends_the_browser_to_the_launchpad() {
        // A browser follows a redirect, never a 404 that names somewhere to go.
        let page = not_found(false);
        assert!(page.status().is_redirection(), "{}", page.status());
        assert_eq!(page.headers()[header::LOCATION], "/");
        assert_eq!(not_found(true).status(), StatusCode::NOT_FOUND);
    }
}
