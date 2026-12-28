//! The diff as the page reads it: its files, the lines it changed, token diffs and noise.

use std::collections::{BTreeMap, BTreeSet};

use ahash::AHashMap as HashMap;
use std::sync::Arc;

use futures_util::future::{BoxFuture, FutureExt, Shared};
use nit_core::Symbol;
use serde_json::Value;
use tokio::sync::OnceCell;

use crate::patch::{self, FileDiff, Kind, Runs};
use crate::tokendiff::{self, Noise, NoiseByHunk, TokenDiff};
use nit_app::sync::lock;
use nit_app::types::Side;

use super::{blocking, side_by_side, too_big, Location, Navigator, SNIPPET_LINES};

/// Which files are in the diff, and which of their lines it added or changed.
pub(super) struct DiffInfo {
    pub(super) files: Arc<Vec<FileDiff>>,
    /// In patch order.
    pub(super) names: Arc<[String]>,
    /// Where each name's last diff is in `files`.
    last: HashMap<String, usize>,
    /// The lines each file adds or changes on its new side.
    pub(super) added: HashMap<String, Runs>,
    /// Token diffs already worked out for this patch, by path: the page asks again each time a
    /// file is shown, the rating and the hidden noise read them too, and a new patch is a new
    /// `DiffInfo`. Asks for one file at once compare it once.
    pub(super) token_diffs: moka::future::Cache<String, Option<Arc<TokenDiff>>>,
    /// What this patch can break, once worked out (`impact.rs`): by name and syntax, and with
    /// the language servers' answers once they have all given one.
    pub(super) impact: OnceCell<super::impact::Impact>,
    pub(super) impact_exact: OnceCell<Value>,
    /// The language servers' references for a changed declaration, by its place, once one has
    /// given them: a later question goes on from where the last one's time ran out.
    pub(super) exact_places:
        moka::future::Cache<(String, u32, u32), Vec<nit_lsp::code_intel::Place>>,
}

/// The most highlighted ranges the token diffs kept for one patch hold, and the most places
/// kept of the language servers' answers.
pub(super) const MOST_KEPT_SPANS: u64 = 500_000;
pub(super) const MOST_KEPT_PLACES: u64 = 100_000;

/// A patch being read, or read: the reading every ask for it shares.
#[derive(Clone)]
pub(super) struct PatchReading {
    pub(super) text: Arc<String>,
    /// Its length and hash, to tell a reading of the same patch under a lock without comparing
    /// the text there.
    pub(super) key: (usize, u128),
    pub(super) info: Shared<BoxFuture<'static, Arc<DiffInfo>>>,
}

impl PatchReading {
    pub(super) fn of(text: Arc<String>, key: (usize, u128)) -> Self {
        Self::read_by(text, key, DiffInfo::read)
    }

    /// A reading that panics is a bug: the patch then reads as no files, rather than being read
    /// again on an async thread, where the same panic would reach every ask waiting for it.
    fn read_by(text: Arc<String>, key: (usize, u128), read: fn(&Arc<String>) -> DiffInfo) -> Self {
        let mine = Arc::clone(&text);
        let info = async move {
            let read = tokio::task::spawn_blocking(move || read(&mine)).await;
            Arc::new(read.unwrap_or_else(|_| DiffInfo::read(&Arc::default())))
        };
        Self {
            text,
            key,
            info: info.boxed().shared(),
        }
    }
}

pub(super) fn patch_key(patch: &str) -> (usize, u128) {
    (patch.len(), xxhash_rust::xxh3::xxh3_128(patch.as_bytes()))
}

impl DiffInfo {
    /// Parses `text`.
    pub(super) fn read(text: &Arc<String>) -> Self {
        let files = patch::parse_shared(text);
        let (mut added, mut last) = (HashMap::new(), HashMap::new());
        let mut names = Vec::new();
        for (i, f) in files.iter().enumerate() {
            if last.insert(f.name.clone(), i).is_none() {
                names.push(f.name.clone());
            }
            added.insert(f.name.clone(), f.added_runs());
        }
        Self {
            files: Arc::new(files),
            names: names.into(),
            last,
            added,
            token_diffs: moka::future::Cache::builder()
                .max_capacity(MOST_KEPT_SPANS)
                .weigher(|_: &String, d: &Option<Arc<TokenDiff>>| {
                    let ranges: usize = d.as_deref().map_or(0, |d| {
                        let sides = d.additions.values().chain(d.deletions.values());
                        sides.map(Vec::len).sum()
                    });
                    u32::try_from(ranges + 1).unwrap_or(u32::MAX)
                })
                .build(),
            impact: OnceCell::new(),
            impact_exact: OnceCell::new(),
            exact_places: moka::future::Cache::builder()
                .max_capacity(MOST_KEPT_PLACES)
                .weigher(|_: &(String, u32, u32), places: &Vec<_>| {
                    u32::try_from(places.len() + 1).unwrap_or(u32::MAX)
                })
                .build(),
        }
    }

    /// Whether the diff adds or changes `line` of `path`.
    pub(super) fn changed(&self, path: &str, line: u32) -> bool {
        self.added.get(path).is_some_and(|a| a.contains(line))
    }

    /// The patch's last diff of `path`.
    pub(super) fn file(&self, path: &str) -> Option<&FileDiff> {
        self.last.get(path).map(|&i| &self.files[i])
    }

    pub(super) fn location(&self, path: &str, line: u32, col: u32, text: &str) -> Location {
        Location {
            path: path.to_owned(),
            line,
            col,
            text: text.trim().to_owned(),
            in_diff: self.added.contains_key(path),
            changed: self.changed(path, line),
            kind: None,
            snippet: None,
            snippet_start: None,
            side: None,
            removed: false,
        }
    }

    pub(super) fn definition(&self, path: &str, sym: &Symbol, text: &str) -> Location {
        let lines: Vec<&str> = text.split('\n').collect();
        let line_text = lines
            .get(sym.name_line.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("");
        let end = sym.end_line.min(sym.line + SNIPPET_LINES - 1) as usize;
        let start = (sym.line.saturating_sub(1) as usize).min(lines.len());
        Location {
            kind: Some(sym.kind),
            snippet: Some(lines[start..end.clamp(start, lines.len())].join("\n")),
            snippet_start: Some(sym.line),
            ..self.location(path, sym.name_line, sym.name_col, line_text)
        }
    }
}

/// File path to hunk indexes.
pub(super) type NoiseHunks = BTreeMap<String, BTreeSet<usize>>;

/// What noise was worked out for: the kinds hidden, joined, and the patch's hash.
pub(super) type NoiseKey = (String, u128);

impl Navigator {
    /// The review's patch, as its owner keeps it: a question about it then reads it where it is
    /// rather than keeping a copy (50 MB, for a big review).
    pub fn offer(&self, patch: &Arc<String>) {
        *lock(&self.offered) = Arc::downgrade(patch);
    }

    /// The patch's files as nit reads them, kept for the next question about the same patch.
    #[must_use]
    pub async fn diff_files(&self, patch: &str) -> Arc<Vec<FileDiff>> {
        Arc::clone(&self.diff_info(patch).await.files)
    }

    /// What the last patch read says, when it is `patch`.
    pub(super) async fn kept_diff(&self, patch: &str) -> Option<Arc<DiffInfo>> {
        let kept = lock(&self.diff).clone()?;
        if *kept.text != *patch {
            return None;
        }
        Some(kept.info.await)
    }

    /// What `patch` says. The last patch read is kept; a new one is read once however many ask
    /// for it, off the async threads and outside any lock.
    pub(super) async fn diff_info(&self, patch: &str) -> Arc<DiffInfo> {
        if let Some(info) = self.kept_diff(patch).await {
            return info;
        }
        let key = patch_key(patch);
        let (reading, new) = {
            let mut kept = lock(&self.diff);
            if let Some(first) = kept.as_ref().filter(|k| k.key == key) {
                // Another ask for this patch got here first: its reading is shared.
                (first.clone(), false)
            } else {
                let mine = PatchReading::of(self.own_text(patch), key);
                *kept = Some(mine.clone());
                (mine, true)
            }
        };
        if new {
            // The tree changed: what the resolver saw of it may not hold.
            self.resolver.clear();
            lock(&self.working).clear();
        }
        // Two texts with one hash: this one is read on its own.
        if *reading.text != *patch {
            return PatchReading::of(self.own_text(patch), key).info.await;
        }
        reading.info.await
    }

    /// `patch` to keep: the very text offered, not only the same, is the owner's, and no copy is
    /// needed.
    fn own_text(&self, patch: &str) -> Arc<String> {
        let offered = lock(&self.offered).upgrade();
        offered
            .filter(|t| t.as_ptr() == patch.as_ptr() && t.len() == patch.len())
            .unwrap_or_else(|| Arc::new(patch.to_owned()))
    }

    /// The path a changed file had, and its text before and after; `None` where there is nothing
    /// to compare: one side only, no grammar, or too big.
    pub(super) async fn both_sides(&self, file: &FileDiff) -> Option<(String, String, String)> {
        if matches!(file.kind, Kind::New | Kind::Deleted) {
            return None;
        }
        let (added, removed) = patch::changed_lines(file);
        if added.is_empty() || removed.is_empty() {
            return None;
        }
        let old_path = file.prev_name.clone().unwrap_or_else(|| file.name.clone());
        nit_core::diff_syntax(&old_path)?;
        nit_core::diff_syntax(&file.name)?;
        let old = self.source(&old_path, Side::Deletions).await?;
        let now = self.source(&file.name, Side::Additions).await?;
        // A file too big for the outline is too big to compare by token as well.
        (!too_big(&old) && !too_big(&now)).then_some((old_path, old, now))
    }

    pub(super) async fn noise_of(&self, file: &FileDiff) -> Option<NoiseByHunk> {
        let (old_path, old, now) = self.both_sides(file).await?;
        let file = file.clone();
        blocking(move || {
            Ok(tokendiff::noise(
                &file,
                (&old_path, &old),
                (&file.name, &now),
            ))
        })
        .await
        .ok()
        .flatten()
    }

    /// A file's changes compared by syntax token, or `None` where nit can't read one side of it.
    pub(super) async fn token_diff_of(&self, file: &FileDiff) -> Option<TokenDiff> {
        let (old_path, old, now) = self.both_sides(file).await?;
        let file = file.clone();
        blocking(move || {
            Ok(tokendiff::token_diff(
                &file,
                (&old_path, &old),
                (&file.name, &now),
            ))
        })
        .await
        .ok()
        .flatten()
    }

    /// `TokenDiff` for one file of `patch`, or null where nit has no grammar for the file, or one
    /// side can't be read: the page keeps its word diff.
    #[allow(clippy::similar_names, reason = "the server's names")]
    pub async fn token_diff(&self, path: &str, patch: &str) -> Value {
        let info = self.diff_info(patch).await;
        self.compared(&info, path)
            .await
            .and_then(|d| serde_json::to_value(&*d).ok())
            .unwrap_or(Value::Null)
    }

    /// How many lines the blocks a change only moved have, where they left and where they went,
    /// for each of `paths` in `patch`, in order.
    pub async fn moved_lines(&self, paths: &[&str], patch: &str) -> Vec<u32> {
        let info = self.diff_info(patch).await;
        let each: Vec<_> = paths.iter().map(|p| self.moved_in(&info, p)).collect();
        let counts = side_by_side(each).await;
        counts.into_iter().map(Option::unwrap_or_default).collect()
    }

    pub(super) async fn moved_in(&self, info: &DiffInfo, path: &str) -> Option<u32> {
        let file = info.file(path)?;
        let (_, old, now) = self.both_sides(file).await?;
        let file = file.clone();
        blocking(move || Ok(tokendiff::moved_lines(&file, &old, &now)))
            .await
            .ok()
    }

    /// One file of the patch compared by token, once for each patch.
    pub(super) async fn compared(&self, info: &DiffInfo, path: &str) -> Option<Arc<TokenDiff>> {
        let file = info.file(path)?;
        let compare = async { self.token_diff_of(file).await.map(Arc::new) };
        info.token_diffs.get_with(path.to_owned(), compare).await
    }

    /// The hunks of one changed file whose changes are only the kinds in `hide`. `info` is its
    /// patch's, where that is the one kept, so a comparison made for the page serves here too.
    pub(super) async fn noise_in(
        &self,
        file: FileDiff,
        info: Option<&DiffInfo>,
        hide: &[Noise],
    ) -> (String, BTreeSet<usize>) {
        let likely = tokendiff::noise_candidates(&file);
        if likely.is_empty() {
            return (file.name, BTreeSet::new());
        }
        // The page may have the whole comparison already; on its own, noise needs only the tokens.
        let done = match info {
            Some(info) => info.token_diffs.get(&file.name).await,
            None => None,
        };
        let kinds = match done {
            Some(done) => done.map(|d| d.noise.clone()),
            None => self.noise_of(&file).await,
        };
        let confirmed = kinds.map_or_default(|k| tokendiff::noise_hunks(&k, hide));
        let hunks = likely
            .into_iter()
            .filter(|h| confirmed.contains(h))
            .collect();
        (file.name, hunks)
    }

    /// For each file, the hunks (by index) whose changes are only the noise kinds in `hide`: a
    /// call reflowed over more lines, a trailing comma, imports in another order. Only files
    /// with a likely hunk are compared.
    pub async fn noise_hunks(
        &self,
        patch: &str,
        hide: &[Noise],
    ) -> BTreeMap<String, BTreeSet<usize>> {
        let names: Vec<&str> = hide.iter().map(|n| n.name()).collect();
        let key = (names.join(","), patch_key(patch).1);
        let kept = lock(&self.noise).clone();
        if let Some((_, noise)) = kept.filter(|(k, _)| *k == key) {
            return (*noise).clone();
        }
        // Asked, not made: one read without whitespace doesn't take the place of the page's own.
        let info = self.kept_diff(patch).await;
        let files = info
            .as_ref()
            .map_or_else(|| Arc::new(patch::parse(patch)), |i| Arc::clone(&i.files));
        let each: Vec<_> = files
            .iter()
            .map(|file| self.noise_in(file.clone(), info.as_deref(), hide))
            .collect();
        let out: BTreeMap<_, _> = side_by_side(each)
            .await
            .into_iter()
            .filter(|(_, hunks)| !hunks.is_empty())
            .collect();
        *lock(&self.noise) = Some((key, Arc::new(out.clone())));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reading thread's panic stays there: every ask waiting on the reading gets a patch of
    /// no files, and none of them panics.
    #[tokio::test]
    async fn a_reading_that_panics_reads_as_no_files() {
        let text = Arc::new("diff --git a/x b/x\n".to_owned());
        let reading = PatchReading::read_by(text, (0, 0), |_| panic!("a bug in the reading"));
        let (a, b) = tokio::join!(reading.info.clone(), reading.info.clone());
        assert!(a.files.is_empty() && b.files.is_empty());
    }

    /// Each file's last diff is found by its name, in a patch of many files.
    #[test]
    fn a_large_patchs_files_are_found_by_name() {
        use std::fmt::Write as _;
        const FILES: usize = 50_000;
        let patch = (0..FILES).fold(String::new(), |mut patch, i| {
            let _ = write!(
                patch,
                "diff --git a/f{i}.ts b/f{i}.ts\n--- a/f{i}.ts\n+++ b/f{i}.ts\n@@ -1 +1 @@\n-a\n+b\n"
            );
            patch
        });
        let info = DiffInfo::read(&Arc::new(patch));
        for i in 0..FILES {
            assert!(info.file(&format!("f{i}.ts")).is_some());
        }
        assert_eq!(info.names.len(), FILES);
    }
}
