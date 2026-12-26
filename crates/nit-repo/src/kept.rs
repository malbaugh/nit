//! What a review's list showed of each file, kept on disk between runs: one redb file in nit's
//! data folder (`parts.redb`). A row is kept by what its file's part is written from
//! ([`crate::review_patch::row_key`]: the objects, modes, names, abbreviations, config and
//! drivers), so a kept row never goes stale: another file, or the same file written another way,
//! is another key. After a restart a big review lists without writing every file again (13,000
//! files of Linux: 220 ms, against 16 ms read from here).
//!
//! Each repository's checkout as its watch last read it whole is kept here too, with the moment
//! in the OS's file events it was read at ([`crate::watched`]): after a restart only what changed
//! since is asked of git again.
//!
//! It is a cache: a file nit can't open, one another build wrote, or one past [`MOST_BYTES`] is
//! thrown away and started again. Deleting the file clears it. Without [`keep`] (the tests, the
//! commands that don't start the server) nothing is kept on disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use redb::{Database, ReadableDatabase, TableDefinition};

use crate::review_patch::Row;

const ROWS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("rows");
/// Each repository's checkout, by its folder.
const CHECKOUTS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("checkouts");
const META: TableDefinition<&str, &str> = TableDefinition::new("meta");

/// The file starts again past this size: about eight lists of 13,000 files.
const MOST_BYTES: u64 = 256 * 1024 * 1024;

/// What waits to be written.
#[derive(Default)]
struct Pending {
    /// Rows, by their key's hash.
    rows: Vec<([u8; 16], Vec<u8>)>,
    /// Checkouts, by their folder.
    checkouts: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.checkouts.is_empty()
    }
}

struct Kept {
    /// `None` once closed ([`close`]).
    db: RwLock<Option<Database>>,
    pending: Mutex<Pending>,
    /// Held while what waits is taken and written: a flush waits for one under way.
    writing: Mutex<()>,
    /// Wakes the thread that writes what waits.
    wake: std::sync::mpsc::Sender<()>,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// True while the file is being opened: a read waits for it, so a review read right after the
/// server starts finds what was kept.
static OPENING: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// The longest a read waits for the file to open (it takes 10 to 90 ms).
const OPEN_WAIT: Duration = Duration::from_millis(250);

/// The open file, once it is: waits for one being opened. Blocking.
fn opened() -> Option<&'static Kept> {
    if let Some(kept) = KEPT.get() {
        return Some(kept);
    }
    let opening = OPENING.0.lock().unwrap_or_else(PoisonError::into_inner);
    drop(
        OPENING
            .1
            .wait_timeout_while(opening, OPEN_WAIT, |opening| *opening)
            .unwrap_or_else(PoisonError::into_inner),
    );
    KEPT.get()
}

fn opening(now: bool) {
    *OPENING.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
    OPENING.1.notify_all();
}

/// A key's bytes: a hash of it, as the keys are long (a row's names every time).
fn hashed(key: &str) -> [u8; 16] {
    xxhash_rust::xxh3::xxh3_128(key.as_bytes()).to_le_bytes()
}

fn written_by(db: &Database, build: &str) -> bool {
    let known = || {
        let table = db.begin_read().ok()?.open_table(META).ok()?;
        Some(table.get("build").ok()??.value() == build)
    };
    known().unwrap_or(false)
}

fn write(db: &Database, pending: &Pending, build: Option<&str>) -> Option<()> {
    let mut txn = db.begin_write().ok()?;
    // The server is stopped, not closed: with the allocator's state in each commit, opening the
    // file after that is instant, where without it redb reads the whole file to repair it.
    txn.set_quick_repair(true);
    {
        let mut rows = txn.open_table(ROWS).ok()?;
        for (key, value) in &pending.rows {
            rows.insert(key.as_slice(), value.as_slice()).ok()?;
        }
        let mut checkouts = txn.open_table(CHECKOUTS).ok()?;
        for (root, value) in &pending.checkouts {
            checkouts.insert(root.as_slice(), value.as_slice()).ok()?;
        }
        if let Some(build) = build {
            txn.open_table(META).ok()?.insert("build", build).ok()?;
        }
    }
    txn.commit().ok()
}

/// The database at `path`, for rows as `build` of nit writes them. `None` when the file can't be
/// made: nit lists as it did without one.
fn open(path: &Path, build: &str) -> Option<Database> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MOST_BYTES) {
        let _ = std::fs::remove_file(path);
    }
    let mut db = match Database::create(path) {
        // Another nit has it: that one keeps the rows.
        Err(redb::DatabaseError::DatabaseAlreadyOpen) => return None,
        opened => opened.ok(),
    };
    if !db.as_ref().is_some_and(|db| written_by(db, build)) {
        // Another build's rows, or not a file redb reads: start again.
        drop(db.take());
        let _ = std::fs::remove_file(path);
        db = Database::create(path).ok();
        write(db.as_ref()?, &Pending::default(), Some(build))?;
    }
    db
}

impl Kept {
    /// Writes what waits, in one commit.
    fn flush(&self) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let pending =
            std::mem::take(&mut *self.pending.lock().unwrap_or_else(PoisonError::into_inner));
        let db = self.db.read().unwrap_or_else(PoisonError::into_inner);
        if let (Some(db), false) = (db.as_ref(), pending.is_empty()) {
            let _ = write(db, &pending, None);
        }
    }
}

/// Writes each list's rows as they come, in one commit each, off the list's way.
fn writer(woken: &Receiver<()>) {
    while woken.recv().is_ok() {
        while woken.try_recv().is_ok() {}
        if let Some(kept) = KEPT.get() {
            kept.flush();
        }
    }
}

/// Keeps lists' rows at `path` from now on, when the file can be made: once a process. The file
/// is opened beside the server's start (making it takes 50 ms); a list read before it is open
/// writes its files, as without it.
pub fn keep(path: &Path, build: &str) {
    let (path, build): (PathBuf, String) = (path.to_owned(), build.to_owned());
    opening(true);
    std::thread::spawn(move || {
        let Some(db) = open(&path, &build) else {
            opening(false);
            return;
        };
        let (wake, woken) = channel();
        let kept = Kept {
            db: RwLock::new(Some(db)),
            pending: Mutex::default(),
            writing: Mutex::default(),
            wake,
        };
        let first = KEPT.set(kept).is_ok();
        opening(false);
        if first {
            writer(&woken);
        }
    });
}

/// The kept rows of these keys, by key: those found. Blocking.
pub(crate) fn rows<'k>(keys: impl IntoIterator<Item = &'k String>) -> HashMap<String, Row> {
    let Some(kept) = opened() else {
        return HashMap::new();
    };
    let db = kept.db.read().unwrap_or_else(PoisonError::into_inner);
    let found = || {
        let table = db.as_ref()?.begin_read().ok()?.open_table(ROWS).ok()?;
        Some(
            keys.into_iter()
                .filter_map(|key| {
                    let value = table.get(hashed(key).as_slice()).ok()??;
                    Some((key.clone(), Row::decode(value.value())?))
                })
                .collect(),
        )
    };
    found().unwrap_or_default()
}

/// Keeps these rows, written in a moment.
pub(crate) fn keep_rows<'r>(rows: impl IntoIterator<Item = (&'r String, &'r Row)>) {
    let rows: Vec<_> = rows
        .into_iter()
        .map(|(key, row)| (hashed(key), row.encode()))
        .collect();
    if !rows.is_empty() {
        add(|pending| pending.rows.extend(rows));
    }
}

/// The checkout kept of the repository at `root`, as [`keep_checkout`] was given it. Blocking.
pub(crate) fn checkout(root: &Path) -> Option<Vec<u8>> {
    let db = opened()?.db.read().unwrap_or_else(PoisonError::into_inner);
    let table = db.as_ref()?.begin_read().ok()?.open_table(CHECKOUTS).ok()?;
    let value = table.get(folder(root)).ok()??;
    Some(value.value().to_vec())
}

/// Keeps the repository at `root`'s checkout, written in a moment.
pub(crate) fn keep_checkout(root: &Path, checkout: Vec<u8>) {
    add(|pending| pending.checkouts.push((folder(root).to_vec(), checkout)));
}

fn folder(root: &Path) -> &[u8] {
    root.as_os_str().as_encoded_bytes()
}

/// Adds to what waits, and wakes the writer.
fn add(what: impl FnOnce(&mut Pending)) {
    let Some(kept) = KEPT.get() else {
        return;
    };
    what(&mut kept.pending.lock().unwrap_or_else(PoisonError::into_inner));
    let _ = kept.wake.send(());
}

/// Writes what waits and lets go of the file: the server does before it lets another start,
/// which opens it.
pub fn close() {
    if let Some(kept) = KEPT.get() {
        kept.flush();
        *kept.db.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Opens the store at `path` now, for a test that lists right after.
#[cfg(test)]
pub(crate) fn keep_now(path: &Path) {
    keep(path, "test");
    while KEPT.get().is_none() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Writes what waits now, for a test to read it back.
#[cfg(test)]
pub(crate) fn flush() {
    if let Some(kept) = KEPT.get() {
        kept.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_found_by_key_after_reopening_and_dropped_by_another_build() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("parts.redb");
        let row = Row::new(
            crate::review_patch::ReviewPatch::listed(
                b"diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n",
            ),
            Some(("a".to_owned(), b"y\n".to_vec())),
        );
        let git_writes = Row::new(None, None);
        {
            let db = open(&path, "1").unwrap();
            let pending = Pending {
                rows: vec![
                    (hashed("one"), row.encode()),
                    (hashed("two"), git_writes.encode()),
                ],
                checkouts: Vec::new(),
            };
            write(&db, &pending, None).unwrap();
        }
        let db = open(&path, "1").unwrap();
        let table = db.begin_read().unwrap().open_table(ROWS).unwrap();
        let found = |key: &str| {
            let value = table.get(hashed(key).as_slice()).unwrap()?;
            Row::decode(value.value())
        };
        let one = found("one").unwrap();
        let piece = one.piece().unwrap();
        assert_eq!(
            (piece.head(), piece.add(), piece.del(), piece.spacing_only()),
            (
                "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n",
                1,
                1,
                false
            )
        );
        assert_eq!(one.start().unwrap().1.as_ref(), b"y\n");
        let two = found("two").unwrap();
        assert!(two.piece().is_none() && two.start().is_none());
        assert!(found("three").is_none());
        drop((table, db));
        // Another build starts again.
        let db = open(&path, "2").unwrap();
        let table = db.begin_read().unwrap().open_table(ROWS).unwrap();
        assert!(table.get(hashed("one").as_slice()).unwrap().is_none());
    }

    #[test]
    fn bytes_not_a_row_are_none() {
        assert!(Row::decode(b"").is_none());
        assert!(Row::decode(&[1, 0, 0]).is_none());
        let mut extra = Row::new(None, None).encode();
        extra.push(9);
        assert!(Row::decode(&extra).is_none());
    }
}
