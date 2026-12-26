//! A review's patch as its list of files, each file's part written when something asks for it: a
//! page shows a few files of a 13,000-file change at a time, and the whole patch is 50 MB.
//!
//! Each file's header and its added and removed lines are worked out when the list is read, on
//! every core, and the part itself is let go. A part git wrote (a file only the checkout has, an
//! untracked file, a file nit leaves to git) is kept as git wrote it.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nit_app::sync::lock;

use rayon::prelude::*;

use crate::patch::{Drivers, How, Owned};

/// One file's part of a patch: where it is, where its header ends, and its added and removed lines.
pub struct Part {
    pub at: Range<usize>,
    pub head: usize,
    pub add: u32,
    pub del: u32,
}

/// Where each file's part of a patch is: from one `diff --git ` line to the next. Text before the
/// first is no file's.
pub fn part_ranges(patch: &[u8]) -> impl Iterator<Item = Range<usize>> + '_ {
    let first = patch.starts_with(b"diff --git ").then_some(0);
    let mut starts = first
        .into_iter()
        .chain(memchr::memmem::find_iter(patch, b"\ndiff --git ").map(|p| p + 1))
        .peekable();
    std::iter::from_fn(move || {
        let start = starts.next()?;
        Some(start..starts.peek().copied().unwrap_or(patch.len()))
    })
}

/// Each file's part of a patch, with its first line.
pub(crate) fn parts_by_header(patch: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> + '_ {
    part_ranges(patch).map(|at| {
        let part = &patch[at];
        let header = part.split(|&b| b == b'\n').next().unwrap_or_default();
        (header, part)
    })
}

/// Each file's part of a git patch, as the page splits it ([`part_ranges`]): the header up to the
/// first hunk, and the hunks' lines that start with `+` and `-`.
#[must_use]
pub fn parts_of(patch: &str) -> Vec<Part> {
    let b = patch.as_bytes();
    part_ranges(b)
        .map(|at| {
            let (start, end) = (at.start, at.end);
            let head =
                memchr::memmem::find(&b[start..end], b"\n@@ ").map_or(end, |p| start + p + 1);
            let (mut add, mut del) = (0, 0);
            // The newline before each of the hunks' lines, the first hunk's own included.
            if head < end {
                for p in memchr::memchr_iter(b'\n', &b[head - 1..end - 1]) {
                    match b[head + p] {
                        b'+' => add += 1,
                        b'-' => del += 1,
                        _ => {}
                    }
                }
            }
            Part { at, head, add, del }
        })
        .collect()
}

/// The file a part of a patch deletes, from its header: `None` for any other part. A name git had
/// to quote is left out: nit asks for names unquoted, so that is one with a quote or a control
/// character.
pub(crate) fn deleted_path(header: &str) -> Option<&str> {
    let mut lines = header.lines();
    let names = lines.next()?.strip_prefix("diff --git a/")?;
    if !lines.next()?.starts_with("deleted file mode ") {
        return None;
    }
    // `a/<name> b/<name>`, the same name twice.
    let name = names.get(..names.len().saturating_sub(3) / 2)?;
    (names.len() > 3 && names == format!("{name} b/{name}")).then_some(name)
}

/// Whether a file's part of a patch changes nothing but spacing: its old lines and its new ones
/// are the same without their whitespace, so `git diff -w` leaves the file out. Read off the patch
/// at hand: asking git takes as long as the patch itself did.
#[must_use]
pub fn changes_only_spacing(patch: &str, part: &Part) -> bool {
    // A header that says more (renamed, new, another mode) is a change of its own.
    let header = &patch[part.at.start..part.head];
    if part.add != part.del
        || header
            .lines()
            .any(|l| EXTENDED.iter().any(|e| l.starts_with(e)))
    {
        return false;
    }
    let lines = |sign: char| {
        patch[part.head..part.at.end]
            .split_inclusive('\n')
            .filter(move |l| l.starts_with([' ', sign]))
            .map(|l| &l.as_bytes()[1..])
    };
    // What git counts as whitespace.
    let bare = |l: &[u8]| -> Vec<u8> {
        let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
        l.iter().copied().filter(|b| !is_space(b)).collect()
    };
    part.head < part.at.end && lines('-').map(bare).eq(lines('+').map(bare))
}

/// The lines of a file's header that say something besides its lines changed.
const EXTENDED: [&str; 7] = [
    "old mode ",
    "new file mode ",
    "deleted file mode ",
    "similarity index ",
    "rename from ",
    "copy from ",
    "Binary files ",
];

/// One file of a review: what its list shows, and its part of the patch.
pub struct Piece {
    head: String,
    add: u32,
    del: u32,
    spacing_only: bool,
    size: usize,
    /// What its part is written from, for one nit writes; none for one git wrote.
    entry: Option<Owned>,
    /// Its part, while it is kept here: one git wrote, or one asked for. Once the whole patch is
    /// written the part is read from there, and none is kept here.
    text: Mutex<Option<Arc<str>>>,
}

impl Piece {
    /// A file's part as git wrote it, or nit did: `None` when it isn't one file's part.
    #[must_use]
    pub fn written(text: &str) -> Option<Self> {
        let mut piece = Self::listed(text)?;
        piece.text = Mutex::new(Some(Arc::from(text)));
        Some(piece)
    }

    /// What the list shows of a part, without the part.
    fn listed(text: &str) -> Option<Self> {
        let [part] = <[Part; 1]>::try_from(parts_of(text)).ok()?;
        Some(Piece {
            head: text[..part.head].to_owned(),
            add: part.add,
            del: part.del,
            spacing_only: changes_only_spacing(text, &part),
            size: text.len(),
            entry: None,
            text: Mutex::default(),
        })
    }

    /// The header of its part: up to its first hunk.
    #[must_use]
    pub fn head(&self) -> &str {
        &self.head
    }

    #[must_use]
    pub fn add(&self) -> u32 {
        self.add
    }

    #[must_use]
    pub fn del(&self) -> u32 {
        self.del
    }

    /// Whether it changes nothing but spacing ([`changes_only_spacing`]).
    #[must_use]
    pub fn spacing_only(&self) -> bool {
        self.spacing_only
    }

    /// Its part's length, in bytes.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// The file a part that deletes it names: `None` for any other part.
    fn deletes(&self) -> Option<&str> {
        match &self.entry {
            Some(e) => (e.entry().status == b'D').then(|| e.entry().from),
            None => deleted_path(&self.head),
        }
    }
}

impl Piece {
    /// What the list shows of it, without its part or what it is written from.
    fn row(&self) -> Self {
        Piece {
            head: self.head.clone(),
            add: self.add,
            del: self.del,
            spacing_only: self.spacing_only,
            size: self.size,
            entry: None,
            text: Mutex::default(),
        }
    }
}

/// What the list showed of a file nit wrote, and the start of the file the writing read; no
/// piece for one git must write.
#[derive(Clone)]
pub(crate) struct Row {
    piece: Option<Arc<Piece>>,
    start: Option<(String, Arc<[u8]>)>,
}

impl Row {
    pub(crate) fn new(piece: Option<Piece>, start: Option<crate::patch::Head>) -> Self {
        Row {
            piece: piece.map(Arc::new),
            start: start.map(|(path, start)| (path, Arc::from(start))),
        }
    }

    /// The piece it shows; `None` for one git must write.
    pub(crate) fn piece(&self) -> Option<Piece> {
        self.piece.as_ref().map(|p| p.row())
    }

    pub(crate) fn start(&self) -> Option<(String, Arc<[u8]>)> {
        self.start.clone()
    }

    /// About how many bytes it keeps.
    pub(crate) fn weight(&self) -> usize {
        self.piece.as_ref().map_or(0, |p| p.head.len())
            + self
                .start
                .as_ref()
                .map_or(0, |(path, start)| path.len() + start.len())
    }

    /// The row as bytes, for keeping it on disk ([`Row::decode`] reads them).
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let field = |out: &mut Vec<u8>, bytes: &[u8]| {
            out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(bytes);
        };
        match &self.piece {
            Some(p) => {
                out.push(1 | u8::from(p.spacing_only) << 1);
                out.extend_from_slice(&p.add.to_le_bytes());
                out.extend_from_slice(&p.del.to_le_bytes());
                out.extend_from_slice(&(p.size as u64).to_le_bytes());
                field(&mut out, p.head.as_bytes());
            }
            None => out.push(0),
        }
        if let Some((path, start)) = &self.start {
            field(&mut out, path.as_bytes());
            field(&mut out, start);
        }
        out
    }

    /// The row [`Row::encode`] wrote; `None` for bytes it didn't write.
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        let mut at = bytes;
        let mut take = |n: usize| -> Option<&[u8]> {
            let (taken, rest) = at.split_at_checked(n)?;
            at = rest;
            Some(taken)
        };
        let flags = *take(1)?.first()?;
        let piece = if flags & 1 == 1 {
            let add = u32::from_le_bytes(take(4)?.try_into().ok()?);
            let del = u32::from_le_bytes(take(4)?.try_into().ok()?);
            let size = usize::try_from(u64::from_le_bytes(take(8)?.try_into().ok()?)).ok()?;
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            let head = String::from_utf8(take(len)?.to_vec()).ok()?;
            Some(Arc::new(Piece {
                head,
                add,
                del,
                spacing_only: flags & 2 == 2,
                size,
                entry: None,
                text: Mutex::default(),
            }))
        } else {
            None
        };
        let start = match take(4) {
            None => None,
            Some(len) => {
                let len = u32::from_le_bytes(len.try_into().ok()?) as usize;
                let path = String::from_utf8(take(len)?.to_vec()).ok()?;
                let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
                Some((path, Arc::from(take(len)?)))
            }
        };
        (at.is_empty()).then_some(Row { piece, start })
    }
}

/// What a file's part is written from: the entry (its ids, abbreviated as the header shows them,
/// modes, status and names), the config's way of writing, and the drivers of its paths.
pub(crate) fn row_key(how: &How, e: &crate::listing::Entry<'_>, drivers: &Drivers) -> String {
    format!(
        "{}\0{}\0{} {}\0{:?} {:?}",
        how.key(),
        Owned::of(e).key(),
        e.old_short,
        e.new_short,
        drivers.get(e.from),
        drivers.get(e.to),
    )
}

/// How the files nit writes are written again, when asked for.
pub(crate) struct Writer {
    pub(crate) root: PathBuf,
    pub(crate) how: Arc<How>,
    pub(crate) drivers: Arc<Drivers>,
}

/// A review's files and their parts of its patch: see the module's notes.
pub struct ReviewPatch {
    pieces: Vec<Piece>,
    rev: String,
    writer: Option<Writer>,
    /// The whole patch once something read it, and where each file's part starts in it.
    whole: tokio::sync::OnceCell<(Arc<String>, Vec<usize>)>,
}

impl ReviewPatch {
    /// The files of a patch read whole, by git.
    #[must_use]
    pub(crate) fn of_text(patch: &str) -> Self {
        let pieces = parts_of(patch)
            .into_iter()
            .filter_map(|p| Piece::written(&patch[p.at]))
            .collect();
        Self::new(pieces, None)
    }

    /// Its files, for a list made of more than one read.
    pub(crate) fn into_pieces(self) -> Vec<Piece> {
        self.pieces
    }

    pub(crate) fn new(pieces: Vec<Piece>, writer: Option<Writer>) -> Self {
        // What each part is written from: the same for the same patch, in a few milliseconds
        // where hashing the patch itself means writing it.
        let mut hash = xxhash_rust::xxh3::Xxh3::new();
        if let Some(w) = &writer {
            hash.update(w.how.key().as_bytes());
        }
        for p in &pieces {
            hash.update(b"\0");
            match (&p.entry, lock(&p.text).as_deref()) {
                (Some(e), _) => {
                    hash.update(e.key().as_bytes());
                    let driver = |path: &str| writer.as_ref().and_then(|w| w.drivers.get(path));
                    let entry = e.entry();
                    hash.update(
                        format!("{:?}{:?}", driver(entry.from), driver(entry.to)).as_bytes(),
                    );
                }
                (None, Some(text)) => hash.update(text.as_bytes()),
                (None, None) => {}
            }
        }
        ReviewPatch {
            pieces,
            rev: format!("{:032x}", hash.digest128()),
            writer,
            whole: tokio::sync::OnceCell::new(),
        }
    }

    pub(crate) fn lazy(entry: Owned, listed: Piece) -> Piece {
        Piece {
            entry: Some(entry),
            ..listed
        }
    }

    /// What a part nit wrote shows in the list, from the part.
    pub(crate) fn listed(text: &[u8]) -> Option<Piece> {
        Piece::listed(&String::from_utf8_lossy(text))
    }

    /// The files, in the patch's order.
    #[must_use]
    pub fn files(&self) -> &[Piece] {
        &self.pieces
    }

    /// The patch's fingerprint: the same for the same patch, another when any file's part is.
    #[must_use]
    pub fn rev(&self) -> &str {
        &self.rev
    }

    /// The whole patch's length, in bytes.
    #[must_use]
    pub fn size(&self) -> usize {
        self.pieces.iter().map(Piece::size).sum()
    }

    /// Takes out the files whose deletion an untracked file of the same name undoes: what is on
    /// disk is a new file against the base's. Returns their names.
    pub(crate) fn drop_deleted(
        pieces: &mut Vec<Piece>,
        untracked: &std::collections::HashSet<&str>,
    ) -> Vec<String> {
        let mut back = Vec::new();
        pieces.retain(|p| match p.deletes() {
            Some(name) if untracked.contains(name) => {
                back.push(name.to_owned());
                false
            }
            _ => true,
        });
        back
    }

    /// The parts of the files at these places, written now where they aren't yet; `None` for a
    /// place the list doesn't have.
    pub async fn parts(self: &Arc<Self>, at: Vec<usize>) -> Vec<Option<Arc<str>>> {
        let me = Arc::clone(self);
        tokio::task::spawn_blocking(move || at.par_iter().map(|&i| me.part(i)).collect())
            .await
            .unwrap_or_default()
    }

    /// The part of the file at place `i`, kept once written; `None` for a place the list doesn't
    /// have.
    fn part(&self, i: usize) -> Option<Arc<str>> {
        let piece = self.pieces.get(i)?;
        if let Some((whole, starts)) = self.whole.get() {
            return Some(Arc::from(&whole[starts[i]..starts[i + 1]]));
        }
        // Written with the part unlocked: `write` reads a kept one itself. Two asking at once may
        // both write it, and the first kept is the one both get.
        let written = self.write(piece);
        Some(Arc::clone(lock(&piece.text).get_or_insert(written)))
    }

    /// The part of `piece` as nit or git wrote it, not kept.
    fn write(&self, piece: &Piece) -> Arc<str> {
        if let Some(text) = lock(&piece.text).as_ref() {
            return Arc::clone(text);
        }
        let written = piece
            .entry
            .as_ref()
            .zip(self.writer.as_ref())
            .and_then(|(e, w)| crate::patch::write_one(&w.root, &w.how, &e.entry(), &w.drivers));
        // It was written once, when the list was read: the same objects write the same part.
        written.map_or_else(
            || Arc::from(piece.head.as_str()),
            |t| Arc::from(String::from_utf8_lossy(&t)),
        )
    }

    /// The whole patch, written once, for what reads every file: kept while this list is, and
    /// the only copy of its parts from then on.
    pub async fn whole(self: &Arc<Self>) -> Arc<String> {
        let me = Arc::clone(self);
        let (made, _) = self
            .whole
            .get_or_init(|| async move {
                let all = Arc::clone(&me);
                tokio::task::spawn_blocking(move || {
                    let parts: Vec<Arc<str>> =
                        all.pieces.par_iter().map(|p| all.write(p)).collect();
                    let mut text = String::with_capacity(parts.iter().map(|p| p.len()).sum());
                    let mut starts = Vec::with_capacity(parts.len() + 1);
                    for p in parts {
                        starts.push(text.len());
                        text.push_str(&p);
                    }
                    starts.push(text.len());
                    for p in &all.pieces {
                        lock(&p.text).take();
                    }
                    (Arc::new(text), starts)
                })
                .await
                .unwrap_or_default()
            })
            .await;
        Arc::clone(made)
    }

    /// The bytes of parts kept outside the whole patch.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| lock(&p.text).as_ref().map_or(0, |t| t.len()))
            .sum()
    }
}

/// A patch's fingerprint, to tell whether a page has this one. Kept in memory only, never
/// stored, so it needn't be a cryptographic hash: SHA-256 took 0.15 s for a 100,000-file patch
/// (88 MB), and this takes a few milliseconds.
#[must_use]
pub fn patch_hash(patch: &str) -> String {
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(patch.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[tokio::test]
    async fn a_big_patch_read_whole_is_kept_once() {
        let mut patch = String::new();
        for i in 0..20_000 {
            let _ = write!(
                patch,
                "diff --git a/f{i} b/f{i}\nindex 1..2 100644\n--- a/f{i}\n+++ b/f{i}\n@@ -1 +1 @@\n-x{i}\n+y{i}\n"
            );
        }
        let files = Arc::new(ReviewPatch::of_text(&patch));
        assert_eq!(
            files.held(),
            patch.len(),
            "each part git wrote, until it is read whole"
        );
        assert_eq!(files.whole().await.as_str(), patch);
        assert_eq!(files.held(), 0, "the whole patch is the one copy");
        let parts = files.parts(vec![7, 19_999]).await;
        assert!(parts[0]
            .as_deref()
            .unwrap()
            .starts_with("diff --git a/f7 b/f7\n"));
        assert!(parts[1].as_deref().unwrap().ends_with("+y19999\n"));
        assert_eq!(files.held(), 0);
    }

    #[test]
    fn a_part_nit_writes_is_written_when_asked_for_and_kept() {
        let text = "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n";
        let entry = crate::listing::Entry {
            old_mode: "100644",
            new_mode: "100644",
            old: "1",
            new: "2",
            old_short: "1",
            new_short: "2",
            status: b'M',
            score: "",
            from: "a",
            to: "a",
        };
        let lazy = ReviewPatch::lazy(
            Owned::of(&entry),
            ReviewPatch::listed(text.as_bytes()).unwrap(),
        );
        let files = ReviewPatch::new(vec![lazy], None);
        // On a thread of its own: a part that locks itself never returns, and the test fails.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let asked = files.part(0);
            let _ = tx.send((asked, files.part(0), files.held(), files.part(1)));
        });
        let (asked, again, held, missing) = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("asking for a part nit writes returned");
        // With no writer, nit has the header it listed and nothing more to write from.
        let header = "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n";
        assert_eq!(asked.as_deref(), Some(header));
        assert!(
            Arc::ptr_eq(&asked.unwrap(), &again.unwrap()),
            "kept, not written again"
        );
        assert_eq!(held, header.len());
        assert!(missing.is_none());
    }

    #[test]
    fn a_patch_is_cut_at_each_files_first_line() {
        let patch = b"diff --git a/a b/a\n+x\ndiff --git a/b b/b\n-y\n";
        let cut: Vec<_> = parts_by_header(patch).collect();
        assert_eq!(cut.len(), 2);
        assert_eq!(
            cut[1],
            (&b"diff --git a/b b/b"[..], &b"diff --git a/b b/b\n-y\n"[..])
        );
    }

    #[test]
    fn a_deleted_files_name_is_read_off_its_header() {
        let header = "diff --git a/dir/x y.txt b/dir/x y.txt\ndeleted file mode 100644\n";
        assert_eq!(deleted_path(header), Some("dir/x y.txt"));
        assert_eq!(deleted_path("diff --git a/x b/x\nindex 1..2\n"), None);
        assert_eq!(
            deleted_path("diff --git a/é b/é\ndeleted file mode 100644\n"),
            Some("é")
        );
        assert_eq!(
            deleted_path("diff --git a/é b/x\ndeleted file mode 100644\n"),
            None
        );
    }

    #[test]
    fn a_row_reads_back_as_it_was_kept_and_other_bytes_dont() {
        let row = Row::new(
            ReviewPatch::listed(
                b"diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n",
            ),
            Some(("a".to_owned(), b"y\n".to_vec())),
        );
        let read = Row::decode(&row.encode()).unwrap();
        let piece = read.piece().unwrap();
        assert_eq!(
            (piece.head(), piece.add(), piece.del(), piece.spacing_only()),
            (
                "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n",
                1,
                1,
                false
            )
        );
        assert_eq!(read.start().unwrap().1.as_ref(), b"y\n");
        let git_writes = Row::decode(&Row::new(None, None).encode()).unwrap();
        assert!(git_writes.piece().is_none() && git_writes.start().is_none());
        assert!(Row::decode(b"").is_none());
        assert!(Row::decode(&[1, 0, 0]).is_none());
        let mut extra = Row::new(None, None).encode();
        extra.push(9);
        assert!(Row::decode(&extra).is_none());
    }
}
