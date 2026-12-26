//! The shape of a review's change: its largest files and how many lines each changed, kept when
//! the review loads. The Launchpad draws a review from it, and says how far you have read, without
//! reading its diff again.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::state::AppState;
use nit_app::store::{Store, Viewed};
use nit_app::types::FileCategory;

/// The most files kept: more are too small to tell apart on a map.
const MOST: usize = 180;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    path: String,
    add: u32,
    del: u32,
    category: Option<FileCategory>,
    /// What a mark made on the file as it is now holds: of its whole change, and of what the page
    /// shows of it, where that is less.
    seen: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    /// The patch it is of.
    rev: String,
    /// Every changed file, also those past [`MOST`].
    total: usize,
    /// The largest first.
    files: Vec<File>,
}

fn key(review: &str) -> String {
    format!("shape:{review}")
}

/// One of the largest files, as [`keep`] is given it: its path, its added and removed lines, and
/// what a mark made on it as it is now holds.
pub(super) struct Sized {
    pub(super) path: String,
    pub(super) add: u32,
    pub(super) del: u32,
    pub(super) seen: Vec<String>,
}

/// The places of the largest files, of each file's added and removed lines: the ones a shape keeps.
pub(super) fn largest(sizes: &[(u32, u32)]) -> Vec<usize> {
    let mut at: Vec<usize> = (0..sizes.len()).collect();
    at.sort_by_key(|&i| std::cmp::Reverse(sizes[i].0 + sizes[i].1));
    at.truncate(MOST);
    at
}

fn shape_of(
    files: Vec<Sized>,
    total: usize,
    categories: &BTreeMap<String, FileCategory>,
    rev: String,
) -> Shape {
    let files = files
        .into_iter()
        .map(|f| File {
            category: categories.get(&f.path).copied(),
            add: f.add,
            del: f.del,
            seen: f.seen,
            path: f.path,
        })
        .collect();
    Shape { rev, total, files }
}

/// Whether the shape kept is of the change with this fingerprint already.
pub(super) fn is_kept(s: &AppState, rev: &str) -> bool {
    s.store.setting(&key(&s.review))["rev"] == rev
}

/// Keeps the shape of the change a page was just sent: its largest files ([`largest`]) of `total`.
pub(super) fn keep(
    s: &AppState,
    files: Vec<Sized>,
    total: usize,
    categories: &BTreeMap<String, FileCategory>,
    rev: String,
) {
    let shape = shape_of(files, total, categories, rev);
    let _ = s.store.set_setting(&key(&s.review), &json!(shape));
}

/// A review's change as it was last loaded, or `None` for one not opened since nit keeps it.
#[must_use]
pub fn kept(store: &Store, review: &str) -> Option<Shape> {
    serde_json::from_value(store.setting(&key(review))).ok()
}

impl Shape {
    /// Whether each of its files is viewed as it is now.
    fn viewed<'a>(&'a self, marks: &'a [Viewed]) -> impl Iterator<Item = (&'a File, bool)> {
        let marks: HashMap<&str, Option<&str>> = marks
            .iter()
            .map(|v| (v.path.as_str(), v.hash.as_deref()))
            .collect();
        self.files.iter().map(move |f| {
            let is_viewed = marks
                .get(f.path.as_str())
                // Marked before hashes were kept, a file stays viewed.
                .is_some_and(|hash| hash.is_none_or(|h| f.seen.iter().any(|s| s == h)));
            (f, is_viewed)
        })
    }

    /// How far you have read, for a row of the Launchpad: files, and of the lines the share.
    #[must_use]
    pub fn progress(&self, marks: &[Viewed]) -> Progress {
        let mut progress = Progress {
            files: self.total,
            ..Progress::default()
        };
        for (f, is_viewed) in self.viewed(marks) {
            let n = f.add + f.del;
            progress.lines += n;
            if is_viewed {
                progress.viewed += 1;
                progress.lines_viewed += n;
            }
        }
        progress
    }

    /// Its files, for the Launchpad to draw: the largest first, and how many more there are.
    #[must_use]
    pub fn map(&self, marks: &[Viewed]) -> ReviewMap {
        let files = self
            .viewed(marks)
            .map(|(f, viewed)| MapFile {
                path: f.path.clone(),
                add: f.add,
                del: f.del,
                category: f.category,
                viewed,
            })
            .collect();
        ReviewMap {
            files,
            total: self.total,
        }
    }
}

/// How far you have read a review: its files, and the lines in the largest of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "ReadProgress"))]
pub struct Progress {
    files: usize,
    viewed: usize,
    lines: u32,
    lines_viewed: u32,
}

/// `/api/launchpad/{id}/map`: the files of a review's change as it last loaded, the largest
/// first; `total` counts them all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ReviewMap {
    files: Vec<MapFile>,
    total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MapFile {
    path: String,
    add: u32,
    del: u32,
    category: Option<FileCategory>,
    viewed: bool,
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::server::review::seen_hash;
    use nit_code::patch::changed_paths;
    use nit_repo::review_patch::parts_of;

    const PATCH: &str = "diff --git a/a.ts b/a.ts\nindex 1..2 100644\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-a\n+b\n\
        diff --git a/b.ts b/b.ts\nindex 3..4 100644\n--- a/b.ts\n+++ b/b.ts\n@@ -1 +1,3 @@\n-a\n+b\n+c\n+d\n";

    fn shape(patch: &str) -> Shape {
        let parts = parts_of(patch);
        let sizes: Vec<(u32, u32)> = parts.iter().map(|p| (p.add, p.del)).collect();
        let files = largest(&sizes)
            .into_iter()
            .map(|i| {
                let text = &patch[parts[i].at.clone()];
                let name = changed_paths(text).remove(0);
                Sized {
                    seen: vec![seen_hash(&name, text)],
                    add: parts[i].add,
                    del: parts[i].del,
                    path: name,
                }
            })
            .collect();
        shape_of(files, parts.len(), &BTreeMap::new(), "r".into())
    }

    fn mark(path: &str, hash: Option<&str>) -> Viewed {
        Viewed {
            path: path.into(),
            hash: hash.map(Into::into),
        }
    }

    #[test]
    fn the_largest_file_comes_first_with_its_lines() {
        assert_eq!(
            json!(shape(PATCH).map(&[])),
            json!({
                "files": [
                    {"path": "b.ts", "add": 3, "del": 1, "category": null, "viewed": false},
                    {"path": "a.ts", "add": 1, "del": 1, "category": null, "viewed": false},
                ],
                "total": 2,
            })
        );
    }

    #[test]
    fn a_file_counts_as_viewed_until_its_change_does() {
        let shape = shape(PATCH);
        let seen = shape.files[0].seen[0].clone();
        assert_eq!(
            json!(shape.progress(&[mark("b.ts", Some(&seen)), mark("a.ts", Some("older"))])),
            json!({ "files": 2, "viewed": 1, "lines": 6, "linesViewed": 4 })
        );
        assert_eq!(shape.progress(&[mark("a.ts", None)]).viewed, 1);
        assert_eq!(shape.progress(&[mark("gone.ts", None)]).viewed, 0);
    }

    #[test]
    fn only_the_largest_files_are_kept_and_every_file_is_counted() {
        let mut many = String::new();
        for n in 0..MOST + 20 {
            let _ = write!(
                many,
                "diff --git a/{n}.ts b/{n}.ts
--- a/{n}.ts
+++ b/{n}.ts
@@ -1 +1 @@
-a
+b
"
            );
        }
        let shape = shape(&many);
        assert_eq!((shape.files.len(), shape.total), (MOST, MOST + 20));
    }
}
