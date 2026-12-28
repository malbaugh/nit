//! The review's patch against its base: the commits under review, what the checkout changes and
//! the untracked files. git lists the files and pairs renames ([`crate::listing`]), nit writes
//! each file's part from git's objects ([`crate::patch`]), and git writes what nit can't.

use std::collections::HashSet;

use ahash::AHashMap as HashMap;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::{Arc, LazyLock, Mutex};

use futures_util::StreamExt;
use nit_app::sync::{lock, Recent};

use crate::git::{self, PATCH};
use crate::listing::{self, Entry};
use crate::patch::{header, Owned, Starts};
use crate::review_patch::{parts_by_header, Piece, ReviewPatch, Row, Writer};

/// What a review compares: its base, and whether whitespace changes are left out (`-w`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Compared<'a> {
    pub base: &'a str,
    pub ignore_space: bool,
}

impl Compared<'_> {
    /// `git <these>` for its patch, with nit's settings ([`PATCH`]): renames paired or not, of the
    /// base against HEAD's tree (`committed`) or against the working tree.
    fn args(&self, renames: bool, committed: bool) -> Vec<&str> {
        let mut args = PATCH.to_vec();
        args.push(if renames { "-M" } else { "--no-renames" });
        if self.ignore_space {
            args.push("-w");
        }
        args.push(self.base);
        if committed {
            args.push("HEAD");
        }
        args
    }
}

/// The review's patch against `base`: committed, staged, unstaged and untracked changes.
/// `ignore_space` leaves out whitespace changes (-w); a file where only whitespace changed drops out.
pub async fn diff(root: &Path, base: &str, ignore_space: bool) -> String {
    let files = review_patch(root, base, ignore_space).await;
    let whole = files.whole().await;
    drop(files);
    Arc::try_unwrap(whole).unwrap_or_else(|whole| whole.as_str().to_owned())
}

/// How many untracked files are diffed at once: 300 of them took 580 ms all at once and 540 ms
/// sixteen at a time.
const UNTRACKED_AT_ONCE: usize = 16;

/// The review's files against `base`, as [`diff`] has them, each file's part written when asked
/// for.
pub async fn review_patch(root: &Path, base: &str, ignore_space: bool) -> Arc<ReviewPatch> {
    let compared = Compared { base, ignore_space };
    // What the checkout changes and adds, read while the commits' listings are: from the watch
    // of it, or asked of git, each on its own, when the repository isn't watched.
    let kept = futures_util::FutureExt::shared(Box::pin(async {
        crate::watched::checkout(root).await.map(Arc::new)
    }));
    let own = {
        let kept = kept.clone();
        async move {
            match kept.await {
                Some(kept) => Some(kept.0.clone()),
                None => listing::changed_from_head(root, &[]).await,
            }
        }
    };
    // Each new file's part is written here, while the commits' listings are read.
    let untracked = async {
        let listed = match kept.await {
            Some(kept) => kept.1.clone(),
            None => listing::untracked(root, &[]).await.unwrap_or_default(),
        };
        let files: Vec<String> = String::from_utf8_lossy(&listed)
            .split('\0')
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
            .collect();
        added_files(root, files).await
    };
    let ((mut pieces, writer), added) =
        tokio::join!(Box::pin(tracked_files(root, compared, own)), untracked);
    // A file the commits deleted that is back on disk, untracked: its one entry is what it is
    // now against the base's, so the deletion's own entry goes.
    let back: HashSet<String> = if added.is_empty() {
        HashSet::new()
    } else {
        let untracked: HashSet<&str> = added.iter().map(|(f, _)| f.as_str()).collect();
        ReviewPatch::drop_deleted(&mut pieces, &untracked)
            .into_iter()
            .collect()
    };
    // What nit couldn't write, git does: one process per file (git has no way to ask for
    // several), a few at a time, in order, so hundreds of them don't start at once.
    let written: Vec<Option<Vec<u8>>> =
        futures_util::stream::iter(added.into_iter().map(|(file, part)| {
            let deleted = back.contains(&file);
            async move {
                match part {
                    Some(part) if !deleted => Some(part),
                    _ => added_file(root, compared, file, deleted)
                        .await
                        .map(|o| o.stdout),
                }
            }
        }))
        .buffered(UNTRACKED_AT_ONCE)
        .collect()
        .await;
    for part in written.into_iter().flatten() {
        let text = String::from_utf8_lossy(&part);
        pieces.extend(
            crate::review_patch::parts_of(&text)
                .into_iter()
                .filter_map(|p| Piece::written(&text[p.at])),
        );
    }
    Arc::new(ReviewPatch::new(pieces, writer))
}

/// An untracked file as a patch: one that adds it, or, when the commits under review deleted a
/// file of its name (`deleted`), its change from the base's. Two entries for one path, a deletion
/// and an addition, are not a file the page can show.
async fn added_file(
    root: &Path,
    compared: Compared<'_>,
    file: String,
    deleted: bool,
) -> Option<Output> {
    if !deleted {
        let added = ["--no-index", "--", "/dev/null", &file];
        return git::run(root, PATCH.into_iter().chain(added)).await;
    }
    let was = format!("{}:{file}", compared.base);
    let space = compared.ignore_space.then_some("-w");
    git::run(
        root,
        PATCH.into_iter().chain(space).chain([was.as_str(), &file]),
    )
    .await
}

/// Each untracked file with its part as git writes it against nothing, written here on every
/// core ([`crate::patch::write_added`]), or `None` for git to write.
async fn added_files(root: &Path, files: Vec<String>) -> Vec<(String, Option<Vec<u8>>)> {
    if files.is_empty() {
        return Vec::new();
    }
    let mut attributes = git::check_attr(root, &files, &crate::patch::ADDED_ATTRIBUTES).await;
    let asked: Vec<(String, HashMap<String, String>)> = files
        .into_iter()
        .map(|f| {
            let a = attributes.remove(&f).unwrap_or_default();
            (f, a)
        })
        .collect();
    let names: Vec<String> = asked.iter().map(|(f, _)| f.clone()).collect();
    let at = root.to_owned();
    let parts = tokio::task::spawn_blocking(move || {
        crate::patch::how(&at).map(|how| crate::patch::write_added(&at, &how, &asked))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| vec![None; names.len()]);
    names.into_iter().zip(parts).collect()
}

/// The tracked files' parts: git lists the files and pairs renames, and nit writes each file's
/// part from git's objects on every core, left to be written when asked for ([`ReviewPatch`]).
/// git writes what nit can't, in two runs for all of those files; and the whole patch when that
/// is most of it, or when whitespace is left out. `own` is what the checkout changes against
/// HEAD ([`listing::changed_from_head`]), read meanwhile.
async fn tracked_files(
    root: &Path,
    compared: Compared<'_>,
    own: impl std::future::Future<Output = Option<Vec<u8>>>,
) -> (Vec<Piece>, Option<Writer>) {
    let whole = |text: Vec<u8>| {
        (
            ReviewPatch::of_text(&String::from_utf8_lossy(&text)).into_pieces(),
            None,
        )
    };
    if compared.ignore_space {
        return whole(by_git(root, compared).await);
    }
    let Some((full, short)) = listings(root, compared.base, own).await else {
        return whole(by_git(root, compared).await);
    };
    let (raw, short) = (Arc::new(full), Arc::new(short));
    let Some(paths) = listing::listed(&raw).map(|entries| {
        let mut paths: Vec<String> = entries
            .iter()
            .flat_map(|e| [e.from.to_owned(), e.to.to_owned()])
            .collect();
        paths.dedup();
        paths
    }) else {
        return whole(by_git(root, compared).await);
    };
    let drivers: Arc<crate::patch::Drivers> = Arc::new(
        git::check_attr(root, &paths, &["diff"])
            .await
            .into_iter()
            .filter_map(|(path, mut attrs)| Some((path, attrs.remove("diff")?)))
            .collect(),
    );
    let (written, abbrev, from, with) = (
        Arc::clone(&raw),
        Arc::clone(&short),
        root.to_owned(),
        Arc::clone(&drivers),
    );
    // Each part the last list didn't have written on every core and let go: what the list shows
    // of it is kept, for this list and the next.
    let Ok(Some((how, owned, listed))) = tokio::task::spawn_blocking(move || {
        let mut entries = listing::listed(&written)?;
        listing::abbreviated(&mut entries, &abbrev)?;
        let how = crate::patch::how(&from)?;
        let listed: Vec<_> = rows_of(&from, &how, &entries, &with)
            .into_iter()
            .map(|row| row.map(|row| row.piece()))
            .collect();
        let owned: Vec<Owned> = entries.iter().map(Owned::of).collect();
        Some((how, owned, listed))
    })
    .await
    else {
        return whole(by_git(root, compared).await);
    };
    let Some(entries) = listing::listed(&raw) else {
        return whole(by_git(root, compared).await);
    };
    let left: Vec<&Entry<'_>> = entries
        .iter()
        .zip(&listed)
        .filter(|(_, p)| p.as_ref().is_none_or(Option::is_none))
        .map(|(e, _)| e)
        .collect();
    if left.len() > GIT_WRITES {
        return whole(by_git(root, compared).await);
    }
    let Some(mut by_header) = written_by_git(root, compared, &left).await else {
        return whole(by_git(root, compared).await);
    };
    let mut pieces = Vec::with_capacity(entries.len());
    for ((entry, owned), listed) in entries.iter().zip(owned).zip(listed) {
        if let Some(Some(listed)) = listed {
            pieces.push(ReviewPatch::lazy(owned, listed));
        } else if let Some(part) = by_header.remove(header(entry.from, entry.to).as_bytes()) {
            // A file only touched has none: git lists it, and finds no change in it.
            pieces.extend(Piece::written(&String::from_utf8_lossy(&part)));
        }
    }
    let writer = Writer {
        root: root.to_owned(),
        how,
        drivers,
    };
    (pieces, Some(writer))
}

/// The tracked files' patch as [`review_patch`] writes it, without the untracked files.
#[cfg(test)]
pub(crate) async fn tracked_patch(root: &Path, base: &str) -> Vec<u8> {
    let compared = Compared {
        base,
        ignore_space: false,
    };
    let own = listing::changed_from_head(root, &[]);
    let (pieces, writer) = tracked_files(root, compared, own).await;
    let files = Arc::new(ReviewPatch::new(pieces, writer));
    files.whole().await.as_bytes().to_vec()
}

/// The rows the last list of a repository had, and the start of each file it read: what the
/// next list has unchanged isn't written again. A save in the checkout lists every file of the
/// review again, and a big one has 13,000. Never changed once kept: a list keeps a new one.
#[derive(Default)]
struct LastRows {
    /// Each file's row, by what its part is written from ([`crate::review_patch::row_key`]).
    rows: HashMap<String, Row>,
    /// The categories look for a generated header in these.
    starts: Arc<Starts>,
    /// About how many bytes it keeps, weighed once when it is made.
    weight: usize,
}

impl LastRows {
    fn new(rows: HashMap<String, Row>, starts: Starts) -> Self {
        let weight = rows.iter().map(|(k, r)| k.len() + r.weight()).sum();
        Self {
            rows,
            starts: Arc::new(starts),
            weight,
        }
    }
}

/// The repositories whose last rows are kept: nit runs in the background across every review
/// opened, and keeps the few used last.
const LISTS_KEPT: usize = 8;
/// And at most this much of them, about two lists of 13,000 files.
const LISTS_BYTES: usize = 16 * 1024 * 1024;

/// Read and kept in whole: the lock is held to find or put an `Arc`, never to read or weigh one.
static LAST: LazyLock<Mutex<Recent<PathBuf, Arc<LastRows>>>> =
    LazyLock::new(|| Mutex::new(Recent::weighed(LISTS_KEPT, LISTS_BYTES, |last| last.weight)));

/// A listing with whole ids, then the same with git's abbreviations.
type Listings = (Vec<u8>, Vec<u8>);

/// Two commits' listings, with whole ids and with git's abbreviations, by the repository and the
/// two commits: they list the same each time. Asked for at once, they are read once.
static COMMITTED: LazyLock<moka::future::Cache<(PathBuf, String), Arc<Listings>>> =
    LazyLock::new(|| {
        moka::future::Cache::builder()
            .max_capacity(LISTS_BYTES as u64)
            .weigher(|(root, key): &(PathBuf, String), listed: &Arc<Listings>| {
                let bytes = root.as_os_str().len() + key.len() + listed.0.len() + listed.1.len();
                u32::try_from(bytes).unwrap_or(u32::MAX)
            })
            .build()
    });

/// Drops the lists and last-read rows kept in memory, for memory pressure.
pub fn clear_cache() {
    lock(&LAST).clear();
    COMMITTED.invalidate_all();
}

/// The start of each file the last list of `root` read.
pub(crate) fn starts(root: &Path) -> Option<Arc<Starts>> {
    let last = lock(&LAST).get(root).cloned()?;
    Some(Arc::clone(&last.starts))
}

/// The row of each entry, from the rows `root`'s last list kept where an entry is written from
/// the same objects, ways and drivers, and written on every core where it isn't: `None` for an
/// entry git must write. Keeps these rows, and the starts of their files, for the next list.
fn rows_of(
    root: &Path,
    how: &crate::patch::How,
    entries: &[Entry<'_>],
    drivers: &crate::patch::Drivers,
) -> Vec<Option<Row>> {
    let keys: Vec<String> = entries
        .iter()
        .map(|e| crate::review_patch::row_key(how, e, drivers))
        .collect();
    let last = lock(&LAST).get(root).cloned().unwrap_or_default();
    // After a restart, or for a list this run hasn't had: the rows kept on disk.
    let on_disk = crate::kept::rows(keys.iter().filter(|key| !last.rows.contains_key(*key)));
    let from_disk: HashMap<String, Row> = on_disk
        .into_iter()
        .filter_map(|(key, bytes)| Some((key, Row::decode(&bytes)?)))
        .collect();
    let kept = |key: &String| last.rows.get(key).or_else(|| from_disk.get(key));
    let fresh = crate::patch::write_each(
        root,
        how,
        entries,
        drivers,
        |part| ReviewPatch::listed(&part),
        |i| kept(&keys[i]).is_none(),
    );
    let mut written = Vec::new();
    let rows: Vec<Option<Row>> = keys
        .iter()
        .zip(fresh)
        .map(|(key, fresh)| {
            if let Some(row) = kept(key) {
                return Some(row.clone());
            }
            let row = fresh.map(|(piece, start)| Row::new(piece, start));
            written.extend(row.as_ref().map(|row| (key, row.encode())));
            row
        })
        .collect();
    #[cfg(test)]
    tests::count_written(root, written.len());
    crate::kept::keep_rows(written);
    let starts: Starts = rows.iter().flatten().filter_map(Row::start).collect();
    let rows_kept = keys
        .iter()
        .zip(&rows)
        .filter_map(|(key, row)| Some((key.clone(), row.clone()?)))
        .collect();
    let next = Arc::new(LastRows::new(rows_kept, starts));
    lock(&LAST).insert(root.to_owned(), next);
    rows
}

/// The range's listings against the working tree, `--raw -z -M` with whole ids and with git's
/// abbreviations, or `None` when git fails. `own` is what the checkout changes against HEAD.
async fn listings(
    root: &Path,
    base: &str,
    own: impl std::future::Future<Output = Option<Vec<u8>>>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    // HEAD's tree against the base's, read from git's objects, and what the checkout changes:
    // together, the range against the working tree, where a file the checkout changed is listed
    // without an id, for git to write.
    let committed = async {
        let (r, b) = (root.to_owned(), base.to_owned());
        let key = tokio::task::spawn_blocking(move || {
            git::with_repo(&r, |r| {
                let head = r.head_id().ok()?.detach();
                let base = r.rev_parse_single(b.as_str()).ok()?.detach();
                Some(format!("{base} {head}"))
            })
        })
        .await
        .ok()
        .flatten();
        let read = async {
            let range = [base, "HEAD"];
            let (full, short) = tokio::join!(
                listing::range(root, &range, true),
                listing::range(root, &range, false)
            );
            Some(Arc::new((full?, short?)))
        };
        let listed = match key {
            Some(key) => {
                COMMITTED
                    .optionally_get_with((root.to_owned(), key), read)
                    .await
            }
            None => read.await,
        };
        match listed {
            Some(both) => (Some(both.0.clone()), Some(both.1.clone())),
            None => (None, None),
        }
    };
    let (own, (full, short)) = tokio::join!(own, committed);
    let own = own?;
    let joined = match (&full, &short) {
        (Some(full), Some(short)) if !own.is_empty() => listing::with_checkout(full, short, &own),
        _ => None,
    };
    let (full, short) = match joined {
        Some((full, short)) => (Some(full), Some(short)),
        None if own.is_empty() => (full, short),
        // The checkout adds, deletes or renames: git lists the range against it.
        None => {
            let range = [base];
            tokio::join!(
                listing::range(root, &range, true),
                listing::range(root, &range, false)
            )
        }
    };
    Some((full?, short?))
}

/// The most files git writes for nit in runs given their names: beyond, it writes the patch.
const GIT_WRITES: usize = 2_000;

/// git's parts for `left`, by each part's first line: renames in a run of their own, so git pairs
/// them as the listing did, and the rest with renames off. `None` when git fails, or writes a
/// part under a first line the listing has no file for (a name it quotes).
async fn written_by_git(
    root: &Path,
    compared: Compared<'_>,
    left: &[&Entry<'_>],
) -> Option<HashMap<Vec<u8>, Vec<u8>>> {
    let (pairs, singles): (Vec<&&Entry<'_>>, Vec<&&Entry<'_>>) =
        left.iter().partition(|e| e.status == b'R');
    let run_for = |renames: bool, paths: Vec<&str>| {
        let mut asked = compared.args(renames, false);
        asked.push("--");
        asked.extend(paths);
        let asked: Vec<String> = asked.into_iter().map(str::to_owned).collect();
        async move {
            if asked.last().is_some_and(|a| a == "--") {
                return Some(Vec::new());
            }
            git::stdout(root, asked).await
        }
    };
    let paired = run_for(
        true,
        pairs
            .iter()
            .flat_map(|e: &&&Entry<'_>| [e.from, e.to])
            .collect(),
    );
    let single = run_for(
        false,
        singles.iter().map(|e: &&&Entry<'_>| e.from).collect(),
    );
    let (paired, single) = tokio::join!(paired, single);
    let known: HashSet<String> = left.iter().map(|e| header(e.from, e.to)).collect();
    let mut by_header = HashMap::new();
    for out in [paired?, single?] {
        for (head, part) in parts_by_header(&out) {
            if !std::str::from_utf8(head).is_ok_and(|h| known.contains(h)) {
                return None;
            }
            by_header.insert(head.to_vec(), part.to_vec());
        }
    }
    Some(by_header)
}

/// The patch of the tracked files, written by git. When the checkout holds nothing HEAD doesn't,
/// that is HEAD's tree against the base's: git compares two trees in time linear in the files,
/// where its working-tree diff slows faster than the files grow (8 s against 2.4 s for 100,000
/// changed files), and a big one is split by folder across runs on every core (0.3 s). A checkout
/// with changes of its own is read as before.
pub(crate) async fn by_git(root: &Path, compared: Compared<'_>) -> Vec<u8> {
    let committed = compared.args(true, true);
    let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    // Asked while git looks at the working tree (lstat of every file: most of a second for
    // 100,000), and dropped if the checkout has changes of its own.
    let split = async {
        let listed = listing::range(root, &[compared.base, "HEAD"], false).await?;
        let entries = listing::listed(&listed)?;
        in_folders(root, compared, &entries, cores, ONE_RUN).await
    };
    // And the one run a small change needs, at the same time: a big one's is stopped unread.
    let whole = git::command(root)
        .args(&committed)
        .env(git::LITERAL_PATHS.0, git::LITERAL_PATHS.1)
        .kill_on_drop(true)
        .output();
    let own = listing::changed_from_head(root, &[]);
    let mut whole = std::pin::pin!(whole);
    let mut work = std::pin::pin!(async { tokio::join!(own, split) });
    let mut written = None;
    let (own, split) = loop {
        tokio::select! {
            done = &mut work => break done,
            out = &mut whole, if written.is_none() => written = Some(out),
        }
    };
    if !own.is_some_and(|own| own.is_empty()) {
        return git::run(root, compared.args(true, false))
            .await
            .map_or_default(|o| o.stdout);
    }
    if let Some(patch) = split {
        return patch;
    }
    let written = match written {
        Some(out) => out,
        None => whole.await,
    };
    written.ok().map_or_default(|o| o.stdout)
}

/// Below this many changed files git writes the patch in one run.
const ONE_RUN: usize = 2_000;
/// The most pathspecs a run is given: git matches every path against each of them.
const SPECS_PER_RUN: usize = 64;
/// The most renamed paths the run that finds renames is given, for the same reason (about 0.3 s
/// for 1,024 against 100,000 files).
const RENAMED_PATHS: usize = 1_024;

/// The patch git writes of HEAD's tree against the base's for `entries` (its listing, in its
/// order), from runs of whole folders on `cores` cores. They leave renames out; one more run,
/// given just the renamed paths, finds those. Each file's part is then put where the listing has
/// it, found by its exact first line. `None` when the change is too small or too spread out to
/// split, or there are parts the listing doesn't name (a name git quotes): one run then.
async fn in_folders(
    root: &Path,
    compared: Compared<'_>,
    entries: &[Entry<'_>],
    cores: usize,
    one_run: usize,
) -> Option<Vec<u8>> {
    let paths: Vec<Vec<&str>> = entries.iter().map(listing::paths).collect();
    let renames: Vec<&str> = paths
        .iter()
        .filter(|p| p.len() == 2)
        .flatten()
        .copied()
        .collect();
    let runs = by_folder(&paths, cores, one_run);
    if runs.len() < 2 || renames.len() > RENAMED_PATHS {
        return None;
    }
    let (plain, paired) = (compared.args(false, true), compared.args(true, true));
    let mut asked: Vec<(&[&str], Vec<String>)> = runs
        .into_iter()
        .map(|specs| (plain.as_slice(), specs))
        .collect();
    if !renames.is_empty() {
        asked.push((
            paired.as_slice(),
            renames.iter().map(|p| (*p).to_owned()).collect(),
        ));
    }
    // Owned, so the stream of runs is Send whatever lifetimes the paths have.
    let asked: Vec<Vec<String>> = asked
        .into_iter()
        .map(|(args, specs)| {
            args.iter()
                .map(|a| (*a).to_owned())
                .chain(["--".to_owned()])
                .chain(specs)
                .collect()
        })
        .collect();
    let parts: Vec<Option<Vec<u8>>> = futures_util::stream::iter(asked)
        .map(|run_args| async move { git::stdout(root, run_args).await })
        .buffered(cores)
        .collect()
        .await;
    let parts: Vec<Vec<u8>> = parts.into_iter().collect::<Option<_>>()?;
    // Each file's part by its first line. A rename's two paths also come out of the folders as a
    // deletion and an addition, under first lines the listing never asks for.
    let mut by_header: HashMap<&[u8], &[u8]> = HashMap::new();
    for part in &parts {
        for (head, entry) in parts_by_header(part) {
            by_header.entry(head).or_insert(entry);
        }
    }
    let mut patch = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    let mut known = HashSet::new();
    for entry in &paths {
        let (old, new) = (entry[0], entry[entry.len() - 1]);
        let head = header(old, new);
        // A file git writes nothing for (only whitespace changed, under -w) has no part.
        if let Some(part) = by_header.get(head.as_bytes()) {
            patch.extend_from_slice(part);
        }
        known.insert(head);
        if entry.len() == 2 {
            known.extend(entry.iter().map(|p| header(p, p)));
        }
    }
    // A part the listing doesn't name (a name git quotes) means they don't agree.
    by_header
        .keys()
        .all(|h| std::str::from_utf8(h).is_ok_and(|h| known.contains(h)))
        .then_some(patch)
}

/// The changed paths cut into about `cores` runs of whole folders, each a few pathspecs. None
/// when the change is small, or its files are too spread out for a few folders to hold them.
fn by_folder(entries: &[Vec<&str>], cores: usize, one_run: usize) -> Vec<Vec<String>> {
    let mut paths: Vec<&str> = entries.iter().flatten().copied().collect();
    if paths.len() < one_run {
        return Vec::new();
    }
    // Git's order is the bytes' order.
    paths.sort_unstable();
    paths.dedup();
    let target = paths.len().div_ceil(cores);
    // Folders (or files) of at most `target` paths, in order: a folder too big is cut into what
    // it holds.
    let mut units: Vec<(&str, std::ops::Range<usize>)> = Vec::new();
    let mut stack = vec![("", 0..paths.len())];
    while let Some((prefix, range)) = stack.pop() {
        if range.len() <= target {
            // A folder keeps its slash: "a/b/" is the folder's paths, never a file "a/b".
            units.push((prefix, range));
            continue;
        }
        let mut children = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let rest = &paths[at][prefix.len()..];
            let child = match rest.find('/') {
                Some(slash) => &paths[at][..=prefix.len() + slash],
                None => paths[at],
            };
            let end = at
                + paths[at..range.end].partition_point(|p| {
                    p.starts_with(child) && (child.ends_with('/') || *p == child)
                });
            children.push((child, at..end));
            at = end;
        }
        stack.extend(children.into_iter().rev());
    }
    if units.len() > cores * SPECS_PER_RUN {
        return Vec::new();
    }
    // Units into runs of about `target` paths each.
    let mut runs: Vec<Vec<String>> = vec![Vec::new()];
    let mut size = 0;
    for (spec, range) in &units {
        if size >= target {
            runs.push(Vec::new());
            size = 0;
        }
        size += range.len();
        if let Some(run) = runs.last_mut() {
            run.push((*spec).to_owned());
        }
    }
    runs
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::git::tests::{git, repo};

    /// The rows each repository's lists wrote, not kept.
    static WRITTEN: LazyLock<std::sync::Mutex<HashMap<PathBuf, usize>>> =
        LazyLock::new(Default::default);

    pub(crate) fn count_written(root: &Path, rows: usize) {
        *WRITTEN.lock().unwrap().entry(root.to_owned()).or_default() += rows;
    }

    /// The rows `root`'s lists wrote.
    pub(crate) fn written(root: &Path) -> usize {
        WRITTEN
            .lock()
            .unwrap()
            .get(root)
            .copied()
            .unwrap_or_default()
    }

    /// Forgets what this run kept of `root`'s lists in memory, as a restart does.
    pub(crate) fn restart(root: &Path) {
        lock(&LAST).remove(root);
        COMMITTED.invalidate_all();
    }

    #[tokio::test]
    async fn a_patch_cut_into_runs_by_folder_is_the_one_patch() {
        use std::fmt::Write as _;
        let dir = repo();
        let d = dir.path();
        let write = |p: &str, text: &str| {
            let file = d.join(p);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let body = |i: usize, edit: &str| {
            (0..30).fold(String::new(), |mut out, n| {
                let _ = writeln!(out, "line {i} {n}{}", if n == 5 { edit } else { "" });
                out
            })
        };
        let names: Vec<String> = (0..60)
            .map(|i| match i % 6 {
                0 => format!("a/f{i}.ts"),
                1 => format!("a/b/f{i}.ts"),
                2 => format!("c/f{i}.ts"),
                3 => format!("sp ace/f{i}.ts"),
                4 => format!("e-f/f{i}.ts"),
                _ => format!("f{i}.ts"),
            })
            .collect();
        for (i, n) in names.iter().enumerate() {
            write(n, &body(i, ""));
        }
        write("e", "a file that becomes a folder\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "base"]);
        let base = git(d, &["rev-parse", "HEAD"]).trim().to_owned();
        for (i, n) in names.iter().enumerate().skip(1) {
            // Some only gain a trailing space: under -w git writes nothing for them.
            write(n, &body(i, if i % 5 == 0 { " " } else { " changed" }));
        }
        // Renamed into another folder, deleted, and a file turned into a folder: "e" is a
        // pathspec that takes "e/" too, and git puts "e-f/" between them.
        git(d, &["mv", &names[0], "c/moved.ts"]);
        git(d, &["rm", "-q", "-f", &names[7]]);
        git(d, &["rm", "-q", "e"]);
        write("e/inside.ts", "now a folder\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "change"]);
        let compared = Compared {
            base: &base,
            ignore_space: false,
        };
        let spaced = Compared {
            ignore_space: true,
            ..compared
        };
        let whole = git::run(d, compared.args(true, true)).await.unwrap().stdout;
        let listed = listing::range(d, &[&base, "HEAD"], false).await.unwrap();
        let entries = listing::listed(&listed).unwrap();
        assert!(entries.iter().any(|e| e.status == b'R'), "a rename");
        let whole_spaced = git::run(d, spaced.args(true, true)).await.unwrap().stdout;
        assert!(whole_spaced.len() < whole.len(), "-w leaves files out");
        for cores in [2, 3, 4, 7] {
            for (asked, whole) in [(compared, &whole), (spaced, &whole_spaced)] {
                let cut = in_folders(d, asked, &entries, cores, 1).await;
                assert_eq!(
                    String::from_utf8_lossy(&cut.expect("cut into runs")),
                    String::from_utf8_lossy(whole),
                    "{cores} cores, {asked:?}"
                );
            }
        }
        // A small change stays one run.
        assert_eq!(in_folders(d, compared, &entries, 4, 1000).await, None);
        // So does one with a name git quotes: its part's first line isn't the listing's.
        write("c/q\"uote.ts", "quoted\n");
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "quoted"]);
        let listed = listing::range(d, &[&base, "HEAD"], false).await.unwrap();
        let entries = listing::listed(&listed).unwrap();
        assert_eq!(in_folders(d, compared, &entries, 4, 1).await, None);
    }

    #[tokio::test]
    async fn diff_has_tracked_and_untracked_changes() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "one  \ntwo\n").unwrap();
        std::fs::write(root.join("new.txt"), "fresh\n").unwrap();
        let d = diff(root, "main", false).await;
        assert!(d.contains("+two"), "{d}");
        assert!(d.contains("+fresh"), "{d}");
        assert!(d.contains("b/new.txt"), "{d}");
        std::fs::write(root.join("a.txt"), "one  \n").unwrap();
        assert!(!diff(root, "main", true).await.contains("a.txt"));
    }

    /// A file deleted in a commit and back on disk untracked is one entry, not a deletion and
    /// an addition of the same path (sidwebworks/nit#3).
    #[tokio::test]
    async fn a_file_the_branch_deleted_that_is_back_untracked_is_one_entry() {
        let dir = repo();
        let root = dir.path();
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/notes.md"), "original\n").unwrap();
        std::fs::write(root.join("gone.md"), "gone\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "base"]);
        git(root, &["branch", "was"]);
        git(root, &["rm", "-q", "docs/notes.md", "gone.md"]);
        git(root, &["commit", "-qm", "delete them"]);
        let entries =
            |d: &str, path: &str| d.matches(&format!("diff --git a/{path} b/{path}")).count();

        // Back with other text: one entry, a change from the base's.
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/notes.md"), "recreated\n").unwrap();
        let d = diff(root, "was", false).await;
        assert_eq!(entries(&d, "docs/notes.md"), 1, "{d}");
        assert!(d.contains("-original") && d.contains("+recreated"), "{d}");
        assert!(
            !d.contains("new file mode") && d.matches("deleted file mode").count() == 1,
            "{d}"
        );
        // One only deleted is still a deletion.
        assert_eq!(entries(&d, "gone.md"), 1, "{d}");
        assert!(d.contains("-gone"), "{d}");

        // Back as it was in the base: nothing changed, so no entry at all.
        std::fs::write(root.join("docs/notes.md"), "original\n").unwrap();
        let d = diff(root, "was", false).await;
        assert_eq!(entries(&d, "docs/notes.md"), 0, "{d}");
        // Back with only its spacing changed, and spacing left out: no entry either.
        std::fs::write(root.join("docs/notes.md"), "original  \n").unwrap();
        assert_eq!(entries(&diff(root, "was", true).await, "docs/notes.md"), 0);
        assert_eq!(entries(&diff(root, "was", false).await, "docs/notes.md"), 1);
    }

    /// git quotes a name it prints when the name has letters outside ASCII: nit reads names
    /// that are never quoted for that.
    #[tokio::test]
    async fn a_file_named_in_any_letters_is_in_the_patch_and_the_list() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("naïve.txt"), "one\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "named"]);
        std::fs::write(root.join("naïve.txt"), "two\n").unwrap();
        std::fs::write(root.join("café.txt"), "fresh\n").unwrap();
        let d = diff(root, "HEAD", false).await;
        assert!(d.contains("diff --git a/naïve.txt b/naïve.txt"), "{d}");
        assert!(d.contains("diff --git a/café.txt b/café.txt"), "{d}");
        assert!(d.contains("+fresh"), "an untracked one is read: {d}");
        assert_eq!(git::ls_files(root).await, ["a.txt", "naïve.txt"]);
    }

    /// The patch is nit's to read, whatever your git config makes of a diff you read yourself.
    #[tokio::test]
    async fn the_patch_reads_the_same_whatever_your_diff_settings() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "one\n\nthree\nfour\n").unwrap();
        git(root, &["commit", "-qam", "more lines"]);
        std::fs::write(root.join("a.txt"), "one\n\nthree\nFOUR\n").unwrap();
        std::fs::write(root.join("new.txt"), "fresh\n").unwrap();
        let plain = diff(root, "HEAD", false).await;
        assert!(plain.contains("diff --git a/a.txt b/a.txt"), "{plain}");
        for setting in [
            "diff.mnemonicPrefix",
            "diff.noprefix",
            "diff.suppressBlankEmpty",
        ] {
            git(root, &["config", setting, "true"]);
            assert_eq!(diff(root, "HEAD", false).await, plain, "{setting}");
            git(root, &["config", "--unset", setting]);
        }
    }
}
