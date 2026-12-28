//! Outline, definitions, references, search and token diffs for the page, and the search tools
//! an agent gets, over nit-core. Page results are returned
//! as the JSON the page reads.
//!
//! nit-core does the repo-wide work: fff's warm index finds candidate lines, and tree-sitter
//! confirms which are real definitions and which are identifiers rather than text in comments
//! or strings.

use ahash::AHashMap as HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use futures_util::future::FutureExt;
use futures_util::StreamExt;
use nit_core::{EngineError, Lang};

use super::resolve;
use nit_app::sync::lock;
use nit_app::types::Side;

pub use agent::{FoundFile, Hidden, Hit, Hits, Tally};
use diff::{DiffInfo, NoiseHunks, NoiseKey, PatchReading};
pub use impact::Answered;
use imports::Found;
use parsed::{content_hash, words_in};
pub use parsed::{line_of, Parsed};
use search::local_place;
pub use search::{Location, SearchOptions, Uses};

const SNIPPET_LINES: u32 = 15;
/// A file longer than this (in UTF-16 units, as the page counts) isn't parsed for its outline
/// or compared by token.
const MAX_FILE_CHARS: usize = 1_500_000;
/// Parsed files keep their source, so the cache is bounded by how much source it holds.
const MAX_PARSED_CHARS: u64 = 4_000_000;

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, std::num::NonZero::get)
}

/// Runs `each` side by side, as many at once as there are cores, and gives their answers in the order asked.
/// They go on as places free up: one slow file doesn't hold back the ones behind it.
async fn side_by_side<F: Future>(each: Vec<F>) -> Vec<F::Output> {
    let numbered = each
        .into_iter()
        .enumerate()
        .map(|(i, f)| f.map(move |answer| (i, answer)));
    let mut answers: Vec<_> = futures_util::stream::iter(numbered)
        .buffer_unordered(cores())
        .collect()
        .await;
    answers.sort_unstable_by_key(|(i, _)| *i);
    answers.into_iter().map(|(_, answer)| answer).collect()
}

fn too_big(text: &str) -> bool {
    text.len() > MAX_FILE_CHARS && text.encode_utf16().count() > MAX_FILE_CHARS
}

/// The longest start of `s` that is at most `n` UTF-16 units: JavaScript's `slice(0, n)`.
fn cut(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// Engine work runs off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, EngineError> + Send + 'static,
) -> Result<T, String> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// When a file was last written, and its size.
type Stamp = (SystemTime, u64);

pub struct Navigator {
    root: PathBuf,
    /// The repo root may be reached through a symlink; resolved imports are real paths.
    real_root: PathBuf,
    /// The old side of every file. It moves when the base is merged in, or fetched and rebased on.
    merge_base: Mutex<Arc<str>>,
    index: index::Index,
    /// Parsed files by their content's hash, weighed by the source they hold.
    parsed: moka::future::Cache<u64, Arc<Parsed>>,
    /// The working tree's files as last parsed, each with the time and size it had: one that
    /// still has them isn't read again. Weak, so `parsed` alone says how much source is held.
    working: Mutex<HashMap<String, (Stamp, Weak<Parsed>)>>,
    /// The last patch read, and what it says.
    diff: Mutex<Option<PatchReading>>,
    /// The review's patch as its owner keeps it ([`Self::offer`]): read, it is used, not copied.
    offered: Mutex<std::sync::Weak<String>>,
    /// The noise last worked out, by the kinds hidden and the patch's hash.
    noise: Mutex<Option<(NoiseKey, Arc<NoiseHunks>)>>,
    /// Import resolution, with its cache of the file system: cleared with each new patch, so an
    /// answer never comes from an older tree.
    resolver: resolve::Imports,
}

impl Navigator {
    /// Reads the code in `root`; `merge_base` is the old side of every file. Its file index starts
    /// with the first search.
    ///
    /// # Errors
    /// When the index cannot be opened.
    pub async fn open(root: &Path, merge_base: &str) -> anyhow::Result<Self> {
        let name = root
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("not a UTF-8 path: {}", root.display()))?;
        let real_root = tokio::fs::canonicalize(root).await?;
        Ok(Self {
            root: root.to_owned(),
            real_root,
            merge_base: Mutex::new(merge_base.into()),
            index: index::Index::open(name),
            parsed: moka::future::Cache::builder()
                .max_capacity(MAX_PARSED_CHARS)
                .weigher(|_: &u64, p: &Arc<Parsed>| {
                    u32::try_from(p.source.len()).unwrap_or(u32::MAX)
                })
                .build(),
            working: Mutex::default(),
            diff: Mutex::new(None),
            offered: Mutex::default(),
            noise: Mutex::new(None),
            resolver: resolve::Imports::new(),
        })
    }

    /// The commit the change is read against.
    #[must_use]
    pub fn merge_base(&self) -> Arc<str> {
        Arc::clone(&lock(&self.merge_base))
    }

    /// Reads the change against `to` from now on. What is kept is keyed by the patch or by a
    /// file's text, so nothing read against the old one answers for the new.
    pub fn move_merge_base(&self, to: &str) {
        *lock(&self.merge_base) = to.into();
    }

    /// A file as a commit other than the merge base has it.
    async fn source_at(&self, path: &str, git_ref: &str) -> Option<String> {
        nit_repo::git::read_at_ref(&self.root, git_ref, path)
            .await
            .ok()
            .flatten()
    }

    async fn source(&self, path: &str, side: Side) -> Option<String> {
        use nit_repo::git;
        match side {
            Side::Deletions => git::read_at_ref(&self.root, &self.merge_base(), path)
                .await
                .ok()
                .flatten(),
            Side::Additions => git::read_working(&self.root, path).await,
        }
    }

    async fn parse(&self, path: &str, source: String) -> Option<Arc<Parsed>> {
        let lang = Lang::from_path(path)?;
        if too_big(&source) {
            return None;
        }
        let hash = content_hash(lang, &source);
        if let Some(hit) = self.parsed.get(&hash).await {
            // Two texts with one hash: this one is parsed on its own, not cached.
            if hit.source != source {
                return blocking(move || Parsed::analyze(lang, source))
                    .await
                    .ok()
                    .map(Arc::new);
            }
            return Some(hit);
        }
        // Requests for one file at once (outline and token diff, say) parse it once.
        let parse = async move {
            blocking(move || Parsed::analyze(lang, source))
                .await
                .map(Arc::new)
        };
        self.parsed.try_get_with(hash, parse).await.ok()
    }

    async fn parsed(&self, path: &str, side: Side) -> Option<Arc<Parsed>> {
        if side == Side::Deletions {
            let source = self.source(path, side).await?;
            return self.parse(path, source).await;
        }
        // Before the read: a file written meanwhile has another stamp, and is read again.
        let stamp = std::fs::metadata(self.root.join(path))
            .and_then(|m| Ok((m.modified()?, m.len())))
            .ok();
        let known = lock(&self.working).get(path).cloned();
        if let Some((_, file)) = known.filter(|(then, _)| Some(*then) == stamp) {
            if let Some(file) = file.upgrade() {
                return Some(file);
            }
        }
        let source = self.source(path, side).await?;
        let file = self.parse(path, source).await?;
        if let Some(stamp) = stamp {
            lock(&self.working).insert(path.to_owned(), (stamp, Arc::downgrade(&file)));
        }
        Some(file)
    }
}

mod agent;
mod change;
mod diff;
mod impact;
mod imports;
mod index;
mod old_form;
mod old_side;
#[cfg(any(test, feature = "testing"))]
pub mod page;
mod parsed;
mod restated;
mod search;
mod spans;

#[cfg(test)]
mod conformance;
#[cfg(test)]
mod tests;
