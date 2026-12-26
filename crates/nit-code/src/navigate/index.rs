//! The repository's file index, asked once it has read every file.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, Shared};
use nit_core::{EngineError, Finder};

use super::blocking;

pub(super) struct Index {
    finder: Arc<Finder>,
    /// Questions wait for the index (at most ten seconds, once): one asked earlier can miss
    /// files. The first to wait starts it: reading every file takes all the cores, which the
    /// diff needs first.
    ready: Shared<BoxFuture<'static, bool>>,
}

impl Index {
    pub(super) fn open(root: &str) -> Self {
        let finder = Arc::new(Finder::new(root));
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
        Self { finder, ready }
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
