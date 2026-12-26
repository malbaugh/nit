//! Where a comment goes: a place as tools name it, and the lines of the diff it lands on.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};

use nit_app::sync::lock;
use nit_app::types::Side;
use nit_code::patch::Hunks;

/// A changed file on one side of the diff, read the way the diff shows it: the checkout for
/// added lines, the merge base for removed ones.
pub async fn read_side(root: &Path, merge_base: &str, side: Side, path: String) -> Option<String> {
    match side {
        Side::Additions => nit_repo::git::read_working(root, &path).await,
        Side::Deletions => nit_repo::git::read_at_ref(root, merge_base, &path)
            .await
            .ok()
            .flatten(),
    }
}

/// The changed files as a call's comments or findings read them, through `text` ([`read_side`]),
/// each side of each file once however many land on it: a removed line is a `git show`.
pub struct Sides<F> {
    text: F,
    read: Mutex<HashMap<(Side, String), Read>>,
}

/// A file's text on one side, or none when it couldn't be read.
type Read = Option<Arc<str>>;

impl<F, Fut> Sides<F>
where
    F: Fn(Side, String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    pub fn new(text: F) -> Self {
        Self {
            text,
            read: Mutex::new(HashMap::new()),
        }
    }

    /// The file at `path` on `side`; `None` when it can't be read.
    pub async fn read(&self, side: Side, path: &str) -> Read {
        let key = (side, path.to_owned());
        if let Some(kept) = lock(&self.read).get(&key) {
            return kept.clone();
        }
        let text: Read = (self.text)(side, path.to_owned()).await.map(Arc::from);
        lock(&self.read).insert(key, text.clone());
        text
    }
}

/// A changed file on one side of the diff, where a comment may go.
pub struct Spot<'a> {
    /// The file's name in the diff, which a draft keeps.
    pub path: &'a str,
    pub side: Side,
    /// Where its lines on that side are read: a renamed file's removed lines are at its old path.
    pub read: &'a str,
    /// The changed lines of each hunk on that side.
    pub hunks: &'a [(i64, i64)],
}

impl<'a> Spot<'a> {
    /// The file of `files` that `path` names on `side`: removed lines may name a renamed file's
    /// old path too.
    #[must_use]
    pub fn on(files: &'a [(String, Hunks)], side: Side, path: &str) -> Option<Self> {
        let (name, file) = files
            .iter()
            .find(|(p, h)| p == path || (side == Side::Deletions && h.old_path == path))?;
        Some(match side {
            Side::Additions => Self {
                path: name,
                side,
                read: name,
                hunks: &file.new,
            },
            Side::Deletions => Self {
                path: name,
                side,
                read: &file.old_path,
                hunks: &file.old,
            },
        })
    }

    /// The hunk lines `start..=end` are in: GitHub takes a comment only on lines of one hunk.
    #[must_use]
    pub fn hunk(&self, start: i64, end: i64) -> Option<(i64, i64)> {
        self.hunks
            .iter()
            .copied()
            .find(|&(a, b)| start <= end && start >= a && end <= b)
    }
}

/// Lines `start..=end` (from 1) of `content`, which a draft keeps to find them again.
#[must_use]
pub fn anchor(content: &str, start: u32, end: u32) -> Vec<String> {
    content
        .split('\n')
        .skip(start.saturating_sub(1) as usize)
        .take(end.saturating_sub(start) as usize + 1)
        .map(str::to_owned)
        .collect()
}

/// A place as tools take it: `path`, `path:line` or `path:start-end`.
#[must_use]
pub fn place(at: &str) -> (String, Option<(u64, Option<u64>)>) {
    let at = at.trim();
    if let Some((path, lines)) = at.rsplit_once(':') {
        let (start, end) = lines
            .split_once('-')
            .map_or((lines, None), |(a, b)| (a, Some(b)));
        if let Ok(start) = start.trim().parse::<u64>() {
            let end = end.and_then(|e| e.trim().parse::<u64>().ok());
            return (path.to_owned(), Some((start, end)));
        }
    }
    (at.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_path_a_line_or_a_range() {
        assert_eq!(place("src/a.ts"), ("src/a.ts".into(), None));
        assert_eq!(place("src/a.ts:12"), ("src/a.ts".into(), Some((12, None))));
        assert_eq!(
            place("src/a.ts:12-40"),
            ("src/a.ts".into(), Some((12, Some(40))))
        );
        assert_eq!(place("C:/x.ts"), ("C:/x.ts".into(), None));
        assert_eq!(
            place("routes/$id.tsx:9"),
            ("routes/$id.tsx".into(), Some((9, None)))
        );
    }
}
