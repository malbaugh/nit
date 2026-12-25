//! The shape of a review's change: its largest files and how many lines each changed, kept when
//! the review loads. The Launchpad draws a review from it, and says how far you have read, without
//! reading its diff again.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::review::{seen_hash, Part};
use super::state::AppState;
use nit_ai::coreview::FileDiffs;
use nit_ai::guidelines::changed_paths;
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

/// `shown` is the patch as the page has it and `text` the whole of it, `rev` their fingerprint.
fn shape_of(
    shown: &str,
    parts: &[Part],
    text: &str,
    categories: &BTreeMap<String, FileCategory>,
    rev: String,
) -> Shape {
    let mut largest: Vec<&Part> = parts.iter().collect();
    largest.sort_by_key(|p| std::cmp::Reverse(p.add + p.del));
    largest.truncate(MOST);
    let whole = FileDiffs::new(text);
    let files = largest
        .into_iter()
        .filter_map(|p| {
            let part = &shown[p.at.clone()];
            let path = changed_paths(part).into_iter().next()?;
            let mut seen = vec![seen_hash(&path, whole.of(&path)), seen_hash(&path, part)];
            seen.dedup();
            Some(File {
                add: p.add,
                del: p.del,
                category: categories.get(&path).copied(),
                seen,
                path,
            })
        })
        .collect();
    Shape {
        rev,
        total: parts.len(),
        files,
    }
}

/// Keeps the shape of the change a page was just sent, when it is not the one kept already.
pub(super) fn keep(
    s: &AppState,
    shown: &str,
    parts: &[Part],
    text: &str,
    categories: &BTreeMap<String, FileCategory>,
    rev: String,
) {
    let key = key(&s.review);
    if s.store.setting(&key)["rev"] == rev.as_str() {
        return;
    }
    let shape = shape_of(shown, parts, text, categories, rev);
    let _ = s.store.set_setting(&key, &json!(shape));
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
    pub fn progress(&self, marks: &[Viewed]) -> Value {
        let (mut files, mut lines, mut all) = (0, 0, 0);
        for (f, is_viewed) in self.viewed(marks) {
            let n = f.add + f.del;
            all += n;
            if is_viewed {
                files += 1;
                lines += n;
            }
        }
        json!({ "files": self.total, "viewed": files, "lines": all, "linesViewed": lines })
    }

    /// Its files, for the Launchpad to draw: the largest first, and how many more there are.
    #[must_use]
    pub fn map(&self, marks: &[Viewed]) -> Value {
        let files: Vec<Value> = self
            .viewed(marks)
            .map(|(f, viewed)| {
                json!({
                    "path": f.path,
                    "add": f.add,
                    "del": f.del,
                    "category": f.category,
                    "viewed": viewed,
                })
            })
            .collect();
        json!({ "files": files, "total": self.total })
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::server::review::parts_of;

    const PATCH: &str = "diff --git a/a.ts b/a.ts\nindex 1..2 100644\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-a\n+b\n\
        diff --git a/b.ts b/b.ts\nindex 3..4 100644\n--- a/b.ts\n+++ b/b.ts\n@@ -1 +1,3 @@\n-a\n+b\n+c\n+d\n";

    fn shape(patch: &str) -> Shape {
        shape_of(patch, &parts_of(patch), patch, &BTreeMap::new(), "r".into())
    }

    fn mark(path: &str, hash: Option<&str>) -> Viewed {
        Viewed {
            path: path.into(),
            hash: hash.map(Into::into),
        }
    }

    #[test]
    fn the_largest_file_comes_first_with_its_lines() {
        let map = shape(PATCH).map(&[]);
        assert_eq!(map["total"], 2);
        assert_eq!(map["files"][0]["path"], "b.ts");
        assert_eq!(map["files"][0]["add"], 3);
        assert_eq!(map["files"][1]["path"], "a.ts");
    }

    #[test]
    fn a_file_counts_as_viewed_until_its_change_does() {
        let shape = shape(PATCH);
        let seen = shape.files[0].seen[0].clone();
        assert_eq!(
            shape.progress(&[mark("b.ts", Some(&seen)), mark("a.ts", Some("older"))]),
            json!({ "files": 2, "viewed": 1, "lines": 6, "linesViewed": 4 })
        );
        assert_eq!(shape.progress(&[mark("a.ts", None)])["viewed"], 1);
        assert_eq!(shape.progress(&[mark("gone.ts", None)])["viewed"], 0);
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
