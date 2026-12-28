//! The repository's file index, asked once it has read every file.
//!
//! One index serves every review of the same checkout: a review of another branch opened in the
//! same folder shares its file listing, content index and watcher instead of building another set
//! over the same files. The index lives while any review of that checkout is open; when the last
//! one closes, its watcher stops and the index is freed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, Shared};
use nit_app::sync::lock;
use nit_core::{EngineError, Finder};

use super::blocking;

/// Ready when one index exists per checkout: `ready` resolves once the index has scanned, or
/// after ten seconds if it is still going.
type Ready = Shared<BoxFuture<'static, bool>>;

struct Engine {
    finder: Arc<Finder>,
    ready: Ready,
}

/// The index of each checkout that has a review open, by its canonical path.
static ENGINES: LazyLock<Mutex<HashMap<PathBuf, Weak<Engine>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) struct Index {
    /// Held so the shared engine outlives this review while it is open.
    _engine: Arc<Engine>,
    finder: Arc<Finder>,
    ready: Ready,
}

impl Index {
    pub(super) fn open(root: &str) -> Self {
        let key = std::fs::canonicalize(root).unwrap_or_else(|_| PathBuf::from(root));
        let mut engines = lock(&ENGINES);
        // Drop engines whose reviews have all closed so their watchers and mappings go with them.
        engines.retain(|_, engine| engine.strong_count() > 0);
        if let Some(engine) = engines.get(&key).and_then(Weak::upgrade) {
            return Self {
                finder: Arc::clone(&engine.finder),
                ready: engine.ready.clone(),
                _engine: engine,
            };
        }
        let finder = Arc::new(Finder::new(&key.to_string_lossy()));
        let waiting = Arc::clone(&finder);
        let ready = async move {
            let started = move || {
                // One that can't start says so to each question.
                waiting.start().is_ok() && waiting.wait_until_ready(Duration::from_secs(10))
            };
            tokio::task::spawn_blocking(started).await.unwrap_or(false)
        }
        .boxed()
        .shared();
        let engine = Arc::new(Engine {
            finder: Arc::clone(&finder),
            ready: ready.clone(),
        });
        engines.insert(key, Arc::downgrade(&engine));
        Self {
            finder,
            ready,
            _engine: engine,
        }
    }

    /// `work`'s answer from the index, once it is ready, off the async threads.
    pub(super) async fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Finder) -> Result<T, EngineError> + Send + 'static,
    ) -> Result<T, String> {
        self.ready.clone().await;
        let finder = Arc::clone(&self.finder);
        blocking(move || work(&finder)).await
    }
}
