//! Who knows the code the review changes (`nit-repo`, `people.rs`): a file's owners for its
//! header, a file's people for the pane beside the code, and the reviewers to suggest. Read from
//! the review's base, and kept in memory: the base changes only when the branch moves.
//! nit only shows them: nothing here writes to the forge.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};

use super::api::{fail, ok, q, ApiError, ApiResult, Q};
use super::state::{AppState, Shared};
use nit_app::sync::lock;
use nit_code::patch::{Kind, Part};
use nit_repo::people::{self, Codeowners, Known, Role};

/// Who knows the code: a file's owners, the reviewers to suggest, and a file's people.
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/owners", get(owners))
        .route("/api/people", get(suggested))
        .route("/api/people/file", get(file_people))
}

/// Files whose people are kept at most; past it the kept ones are dropped and read again when
/// asked.
const KEPT_FILES: usize = 500;
/// How long the pull request's state may take to say who you and its author are: it is usually
/// kept, and asked for as the review opens.
const GITHUB_WAIT: Duration = Duration::from_secs(2);

type Ranges = Vec<(u32, u32)>;
/// Something read for one merge base (or a key made of one), kept until it moves.
type KeptFor<K, T> = tokio::sync::Mutex<Option<(K, T)>>;
/// A file's people, by its merge base and path, with the ranges they were read for and the last
/// version of the patch that touched those ranges.
type KeptFiles = HashMap<(Arc<str>, String), Kept>;

struct Kept {
    rev: String,
    ranges: Ranges,
    people: Arc<Value>,
}

/// What is kept of who knows the review's code.
#[derive(Default)]
pub struct People {
    /// The CODEOWNERS file at a merge base, read once for it; none when it has none.
    owners: KeptFor<Arc<str>, Option<Arc<Codeowners>>>,
    /// The suggestions, by the merge base and the paths they were made for, and the last
    /// version of the patch that had those paths; the lock is held while they are worked out, so
    /// one reading serves every request waiting for it.
    suggested: KeptFor<(String, String), Arc<Value>>,
    /// A file's people: an edit that touches other lines reads them again.
    files: Mutex<KeptFiles>,
}

/// The CODEOWNERS file at the review's merge base.
async fn codeowners(s: &AppState) -> Option<Arc<Codeowners>> {
    let base = s.merge_base();
    let mut kept = s.people.owners.lock().await;
    if let Some((_, owners)) = kept.as_ref().filter(|(at, _)| *at == base) {
        return owners.clone();
    }
    let owners = people::codeowners(&s.root, &base).await.map(Arc::new);
    *kept = Some((base, owners.clone()));
    owners
}

/// What CODEOWNERS says of `path`: the file it was read from, the rule that decides, and the
/// owners; the file is null where the repository has none, and the rule where none matches.
fn owners_json(owners: Option<&Codeowners>, path: &str) -> Value {
    let Some(file) = owners else {
        return json!({ "file": null, "rule": null, "owners": [] });
    };
    let owned = file.of(path);
    json!({
        "file": file.file,
        "rule": owned.as_ref().map(|o| o.rule),
        "owners": owned.map_or(&[][..], |o| o.owners),
    })
}

/// The owners of one file, for its header: no history is read.
pub(super) async fn owners(State(s): State<Shared>, Query(query): Q) -> ApiResult {
    let path = q(&query, "path");
    if !s.valid_path(path) {
        return Err(fail(400, "invalid path"));
    }
    ok(owners_json(codeowners(&s).await.as_deref(), path))
}

/// The change's authors and you: by git, and by GitHub when the pull request's state says.
async fn known(s: &AppState) -> Known {
    let mut known = Known::of(&s.root, &s.merge_base()).await;
    if let Ok(gh) = tokio::time::timeout(GITHUB_WAIT, s.github.state(false)).await {
        if let Some(viewer) = gh["viewer"].as_str() {
            known.add_login(viewer, Role::You);
        }
        if let Some(author) = gh["author"]["login"].as_str() {
            known.add_login(author, Role::Author);
        }
    }
    known
}

/// Who knows one file: its owners, who last changed the lines the review touches, and who keeps
/// it. Read when the file's people are shown, never for every file.
pub(super) async fn file_people(State(s): State<Shared>, Query(query): Q) -> ApiResult {
    let path = q(&query, "path");
    if !s.valid_path(path) {
        return Err(fail(400, "invalid path"));
    }
    let files = s.files(false).await;
    let key = (s.merge_base(), path.to_owned());
    // The same patch touches the same lines: finding a file's part in 13,000 takes a fifth of a
    // second.
    let same = lock(&s.people.files)
        .get(&key)
        .filter(|k| k.rev == files.rev())
        .map(|k| Arc::clone(&k.people));
    let experts = match same {
        Some(people) => people,
        None => read_file_people(&s, &files, key).await?,
    };
    let owners = owners_json(codeowners(&s).await.as_deref(), path);
    ok(json!({ "owners": owners, "experts": experts }))
}

/// Who knows the file `key` names, for the lines this patch touches: read again only when they
/// are other lines than last time.
async fn read_file_people(
    s: &AppState,
    files: &Arc<nit_repo::review_patch::ReviewPatch>,
    key: (Arc<str>, String),
) -> Result<Arc<Value>, ApiError> {
    let path = key.1.as_str();
    let part = super::review::parts_for(files, &[path.to_owned()])
        .await
        .remove(path)
        .unwrap_or_default();
    let Some(diff) = nit_code::patch::parse(&part).into_iter().next() else {
        return Err(fail(404, "This file isn't part of the review."));
    };
    let ranges = touched(&diff);
    let rev = files.rev().to_owned();
    if let Some(kept) = lock(&s.people.files)
        .get_mut(&key)
        .filter(|k| k.ranges == ranges)
    {
        kept.rev = rev;
        return Ok(Arc::clone(&kept.people));
    }
    // A deleted file's part names it by its old name; a renamed one by both.
    let at_base = match diff.kind {
        Kind::New => None,
        _ => Some(diff.prev_name.clone().unwrap_or_else(|| diff.name.clone())),
    };
    let known = known(s).await;
    let read = people::file_experts(&s.root, &key.0, at_base.as_deref(), path, &ranges, &known);
    let people = Arc::new(json!(read.await));
    let mut kept = lock(&s.people.files);
    if kept.len() >= KEPT_FILES {
        kept.clear();
    }
    let read_for = Kept {
        rev,
        ranges,
        people: Arc::clone(&people),
    };
    kept.insert(key, read_for);
    Ok(people)
}

/// The base's lines the change touches, as ranges: the lines it removes or replaces, and for
/// lines it only adds, the base's lines on either side of them.
fn touched(diff: &nit_code::patch::FileDiff) -> Ranges {
    let mut ranges = Vec::new();
    for hunk in &diff.hunks {
        let mut old = hunk.deletion_start;
        for part in &hunk.parts {
            match *part {
                Part::Context(n) => old += n,
                Part::Change(c) if c.deletions > 0 => {
                    ranges.push((old, old + c.deletions - 1));
                    old += c.deletions;
                }
                Part::Change(_) => ranges.push((old.saturating_sub(1).max(1), old)),
            }
        }
    }
    ranges
}

/// Two or three reviewers for the review, and why each.
pub(super) async fn suggested(State(s): State<Shared>) -> ApiResult {
    ok(&*suggestions(&s).await)
}

/// The suggestions, worked out once for a merge base and the paths the review changes. The
/// warm-up asks after the first screen (`daemon.rs`), so the pane opens on them.
pub async fn suggestions(s: &AppState) -> Arc<Value> {
    let base = s.merge_base();
    let rev = s.files(false).await.rev().to_owned();
    let mut kept = s.people.suggested.lock().await;
    // The same patch has the same paths: listing 13,000 of them again takes a fifth of a second.
    if let Some((_, v)) = kept.as_ref().filter(|((_, at), _)| *at == rev) {
        return Arc::clone(v);
    }
    let paths = s.changed_paths().await;
    let key = format!(
        "{base}\0{:032x}",
        xxhash_rust::xxh3::xxh3_128(paths.join("\0").as_bytes())
    );
    if let Some(((_, at), v)) = kept.as_mut().filter(|((k, _), _)| *k == key) {
        rev.clone_into(at);
        return Arc::clone(v);
    }
    let (owners, known) = tokio::join!(codeowners(s), known(s));
    let found = people::suggest(&s.root, &base, &paths, owners.as_deref(), &known).await;
    let made = Arc::new(json!(found));
    *kept = Some(((key, rev), Arc::clone(&made)));
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges_of(patch: &str) -> Ranges {
        touched(&nit_code::patch::parse(patch)[0])
    }

    #[test]
    fn the_touched_lines_are_those_removed_and_those_around_what_is_only_added() {
        let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,6 +1,7 @@\n one\n-two\n-three\n+2\n four\n five\n+new\n six\n";
        assert_eq!(ranges_of(patch), [(2, 3), (5, 6)]);
        // Lines added at the top have only the line after them.
        let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,3 @@\n+zero\n one\n two\n";
        assert_eq!(ranges_of(patch), [(1, 1)]);
    }
}
