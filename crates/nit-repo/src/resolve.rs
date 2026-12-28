//! A merge, rebase, cherry-pick or revert that stopped on conflicts: what is in conflict, read
//! from git's index (the base, ours and theirs of every unmerged path, whatever
//! `merge.conflictStyle` is), and the three things nit does about it: write a result and stage
//! it, take one side, and put a path back as it was. nit never commits, continues or aborts.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use nit_core::{merge3, Chunk, Proposal};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::git;
use super::proposals::{check_text, wand, Checks, RULES};

/// A side is read as text up to this size; past it the file is one to pick a side of.
const MOST_TEXT: usize = 4_000_000;

/// What a side did to a file taken whole is shown up to this size of patch.
const MOST_PATCH: usize = 400_000;

/// A commit, as a side of the operation or the last change to a file on it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "ConflictSide")
)]
pub struct Label {
    /// The branch, where git knows one; empty otherwise.
    pub name: String,
    pub commit: String,
    pub author: String,
    pub subject: String,
}

/// What git is in the middle of. In a rebase "ours" is the branch being rebuilt onto and
/// "theirs" the commit being replayed, so the page names the sides by these labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "ConflictOperation")
)]
pub struct Operation {
    pub kind: OperationKind,
    pub ours: Label,
    pub theirs: Label,
    /// The commit being brought in, in full: what a saved path belongs to.
    #[serde(skip)]
    pub id: String,
}

/// The git command that stopped, as `git <it> --continue` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum OperationKind {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl OperationKind {
    /// The ref git keeps the commit being brought in at.
    fn theirs_ref(self) -> &'static str {
        match self {
            Self::Merge => "MERGE_HEAD",
            Self::Rebase => "REBASE_HEAD",
            Self::CherryPick => "CHERRY_PICK_HEAD",
            Self::Revert => "REVERT_HEAD",
        }
    }
}

/// A path's entry at one of the index's stages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub mode: String,
    pub id: String,
}

/// A path git left unmerged, with its base, ours and theirs where each exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmerged {
    pub path: String,
    pub stages: [Option<Stage>; 3],
}

impl Unmerged {
    /// What happened to the path, by which sides have it.
    #[must_use]
    pub fn kind(&self) -> UnmergedKind {
        match self.stages.each_ref().map(Option::is_some) {
            [true, true, true] => UnmergedKind::BothModified,
            [false, true, true] => UnmergedKind::BothAdded,
            [true, true, false] => UnmergedKind::DeletedByThem,
            [true, false, true] => UnmergedKind::DeletedByUs,
            [false, true, false] => UnmergedKind::AddedByUs,
            [false, false, true] => UnmergedKind::AddedByThem,
            _ => UnmergedKind::BothDeleted,
        }
    }
}

/// What happened to an unmerged path, as `git status` words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum UnmergedKind {
    BothModified,
    BothAdded,
    DeletedByThem,
    DeletedByUs,
    AddedByUs,
    AddedByThem,
    BothDeleted,
}

/// An unmerged path read for the page.
#[derive(Debug, Default)]
pub struct File {
    /// The merge by lines; `None` when a side is missing, binary or too big to read as text.
    pub chunks: Merged,
    /// For each conflict of `chunks`, what a rule resolves it to ([`wand`]).
    pub rules: Ruled,
    /// Without `chunks`, what each side has instead: ours, theirs.
    pub versions: Option<[Version; 2]>,
    /// The working file as it stands: what a write is checked against.
    pub seen: String,
    /// The last commit that changed the path on each side: ours, theirs.
    pub last: [Option<Label>; 2],
}

/// One side of a path taken whole, for the page to show what is chosen between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "ConflictVersion")
)]
pub struct Version {
    /// In bytes; `None` when the side doesn't have the file.
    pub size: Option<usize>,
    pub shown: Shown,
    /// The side's change to the base; to an empty file where there is no base.
    pub patch: Option<String>,
}

/// What there is to show of a side taken whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Shown {
    /// Its change to the base is in `patch`.
    Lines,
    /// It is the same as the base.
    Same,
    Binary,
    /// Its change is too big to show.
    Big,
}

/// What to make of a path.
pub enum Take {
    Text(String),
    Ours,
    Theirs,
    Delete,
}

async fn label(root: &Path, args: &[&str]) -> Option<Label> {
    let line = git::out(
        root,
        ["log", "-1", "--format=%h%x00%an%x00%s"].iter().chain(args),
    )
    .await;
    let mut parts = line.split('\0').map(str::to_owned);
    Some(Label {
        name: String::new(),
        commit: parts.next().filter(|c| !c.is_empty())?,
        author: parts.next()?,
        subject: parts.next()?,
    })
}

/// The branch at `commit`, when one points right at it.
async fn branch_at(root: &Path, commit: &str) -> String {
    let args = [
        "name-rev",
        "--name-only",
        "--no-undefined",
        "--refs=refs/heads/*",
        "--refs=refs/remotes/*",
        commit,
    ];
    let name = git::out(root, args).await;
    if name.contains(['~', '^']) {
        return String::new();
    }
    name.trim_start_matches("remotes/").to_owned()
}

async fn git_dir(root: &Path) -> PathBuf {
    PathBuf::from(git::out(root, ["rev-parse", "--absolute-git-dir"]).await)
}

/// The operation git stopped in, if any.
pub async fn operation(root: &Path) -> Option<Operation> {
    let dir = git_dir(root).await;
    let has = |name: &str| dir.join(name).exists();
    let read = |name: String| {
        std::fs::read_to_string(dir.join(name))
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    // A rebase replays with cherry-picks, so it is asked about first.
    let rebase = ["rebase-merge", "rebase-apply"]
        .into_iter()
        .find(|d| has(d));
    let kind = if rebase.is_some() {
        OperationKind::Rebase
    } else {
        [
            OperationKind::CherryPick,
            OperationKind::Revert,
            OperationKind::Merge,
        ]
        .into_iter()
        .find(|k| has(k.theirs_ref()))?
    };
    let theirs_ref = kind.theirs_ref();
    let mut ours = label(root, &["HEAD"]).await.unwrap_or_default();
    let mut theirs = label(root, &[theirs_ref]).await.unwrap_or_default();
    if let Some(dir) = rebase {
        ours.name = branch_at(root, &read(format!("{dir}/onto"))).await;
        read(format!("{dir}/head-name"))
            .trim_start_matches("refs/heads/")
            .clone_into(&mut theirs.name);
    } else {
        ours.name = git::current_branch(root).await;
        if kind == OperationKind::Merge {
            theirs.name = branch_at(root, theirs_ref).await;
        }
    }
    let mut id = git::out(root, ["rev-parse", "--verify", "--quiet", theirs_ref]).await;
    if let (true, Some(dir)) = (id.is_empty(), rebase) {
        // `git am` stops with no commit to name: the patch is not one until it applies. The
        // patch's number and the commit it goes onto name the step, so what nit kept of one
        // patch is not taken for the next.
        let (patch, onto) = (read(format!("{dir}/next")), git::head(root).await);
        id = format!("patch {patch} onto {onto}");
    }
    Some(Operation {
        kind,
        ours,
        theirs,
        id,
    })
}

/// Every path the index holds unmerged, in git's order.
pub async fn unmerged(root: &Path) -> Vec<Unmerged> {
    let listed = git::out(root, ["ls-files", "-u", "-z"]).await;
    let mut paths: Vec<Unmerged> = Vec::new();
    // `<mode> <id> <stage>\t<path>`, one per stage a path has.
    for entry in listed.split('\0') {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut meta = meta.split(' ');
        let (Some(mode), Some(id), Some(stage)) = (meta.next(), meta.next(), meta.next()) else {
            continue;
        };
        let Some(slot) = stage.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
            continue;
        };
        if paths.last().is_none_or(|p| p.path != path) {
            paths.push(Unmerged {
                path: path.to_owned(),
                stages: [None, None, None],
            });
        }
        if let Some(stage) = paths.last_mut().and_then(|p| p.stages.get_mut(slot)) {
            *stage = Some(Stage {
                mode: mode.to_owned(),
                id: id.to_owned(),
            });
        }
    }
    paths
}

/// Checks `result` for `path` against the two sides it was made from.
#[must_use]
pub fn check(root: &Path, path: &Unmerged, result: &str) -> Checks {
    let [_, ours, theirs] = path.stages.each_ref().map(Option::as_ref);
    let sides: Vec<String> = [ours, theirs]
        .into_iter()
        .flatten()
        .filter_map(|stage| text(root, Some(stage)))
        .collect();
    let sides: Vec<&str> = sides.iter().map(String::as_str).collect();
    nit_core::Lang::from_path(&path.path).map_or_default(|lang| check_text(lang, &sides, result))
}

/// git's mode for a symbolic link: its blob is the path it names, not a file's lines.
const LINK: &str = "120000";

/// A stage as text; `None` when it is binary, too big or a link. A missing stage is empty text.
fn text(root: &Path, stage: Option<&Stage>) -> Option<String> {
    let Some(stage) = stage else {
        return Some(String::new());
    };
    if stage.mode == LINK {
        return None;
    }
    let bytes = git::blob(root, &stage.id)?;
    if bytes.len() > MOST_TEXT || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The path's base, ours and theirs, when both sides have it as text.
fn sides(root: &Path, path: &Unmerged) -> Option<[String; 3]> {
    let [base, ours, theirs] = path.stages.each_ref().map(Option::as_ref);
    (ours.is_some() && theirs.is_some()).then_some(())?;
    Some([text(root, base)?, text(root, ours)?, text(root, theirs)?])
}

/// A path's lines merged; `None` when a side is missing, binary or too big to read as text.
type Merged = Option<Arc<Vec<Chunk>>>;
/// For each conflict of a merge, what a rule resolves it to.
type Ruled = Arc<Vec<Option<Proposal>>>;

/// A path's merge, kept by the ids of its three stages: the same three blobs merge the same
/// way, and the page asks for the list again every few seconds while a merge is stopped.
static MERGES: LazyLock<moka::future::Cache<[String; 3], Merged>> = LazyLock::new(|| {
    moka::future::Cache::builder()
        .max_capacity(16_000_000)
        .weigher(|_, merged: &Merged| {
            let chars = merged
                .iter()
                .flat_map(|chunks| chunks.iter())
                .map(|c| match c {
                    Chunk::Same(text) => text.len(),
                    Chunk::Conflict {
                        base, ours, theirs, ..
                    } => base.len() + ours.len() + theirs.len(),
                });
            u32::try_from(chars.sum::<usize>()).unwrap_or(u32::MAX)
        })
        .build()
});

/// What the rules make of a path's conflicts, kept the same way, by its name too: the rules
/// depend on what kind of file it is.
static RULED: LazyLock<moka::future::Cache<(String, [String; 3]), Ruled>> =
    LazyLock::new(|| moka::future::Cache::new(256));

/// Drops the merges and rules kept in memory, for memory pressure.
pub fn clear_cache() {
    MERGES.invalidate_all();
    RULED.invalidate_all();
}

fn ids(path: &Unmerged) -> [String; 3] {
    path.stages
        .each_ref()
        .map(|stage| stage.as_ref().map_or_default(|s| s.id.clone()))
}

/// The path's sides merged by lines, when both sides have it as text.
pub async fn merged(root: &Path, path: &Unmerged) -> Merged {
    let (key, root, path) = (ids(path), root.to_owned(), path.clone());
    let merge = async move {
        let read = move || {
            let [base, ours, theirs] = sides(&root, &path)?;
            Some(Arc::new(merge3(&base, &ours, &theirs)))
        };
        tokio::task::spawn_blocking(read).await.ok().flatten()
    };
    MERGES.get_with(key, merge).await
}

/// What the wand's rules make of each conflict of `chunks`. Worked out when a file is
/// opened, not for the list: it parses the file several times.
async fn ruled(root: &Path, path: &Unmerged, chunks: Arc<Vec<Chunk>>) -> Ruled {
    let (root, owned) = (root.to_owned(), path.clone());
    let rule = async move {
        let read = move || {
            let texts = sides(&root, &owned)?;
            let texts = texts.each_ref().map(String::as_str);
            Some(wand(&owned.path, texts, &chunks, RULES))
        };
        let rules = tokio::task::spawn_blocking(read).await.ok().flatten();
        Arc::new(rules.unwrap_or_default())
    };
    RULED.get_with((path.path.clone(), ids(path)), rule).await
}

/// A file that came or went whole, as the patch git writes for it.
fn one_sided(text: &str, came: bool) -> String {
    let count = text.lines().count();
    let (sign, at) = if came {
        ('+', format!("@@ -0,0 +1,{count} @@"))
    } else {
        ('-', format!("@@ -1,{count} +0,0 @@"))
    };
    let mut patch = format!("diff --git a/file b/file\n--- a/file\n+++ b/file\n{at}\n");
    for line in text.lines() {
        patch.push(sign);
        patch.push_str(line);
        patch.push('\n');
    }
    if !text.ends_with('\n') {
        patch.push_str("\\ No newline at end of file\n");
    }
    patch
}

/// What the side `taken` has of a path taken whole, and its change to the base.
async fn version(root: &Path, base: Option<&Stage>, taken: Option<&Stage>) -> Version {
    let read_blob = |stage: Option<&Stage>| {
        let (root, id) = (root.to_owned(), stage.map(|s| s.id.clone()));
        tokio::task::spawn_blocking(move || git::blob_by_id(&root, &id?))
    };
    let has = read_blob(taken).await.ok().flatten();
    let size = has.as_ref().map(Vec::len);
    let not_shown = |shown| Version {
        size,
        shown,
        patch: None,
    };
    let patch = match (base, taken) {
        (None, None) => return not_shown(Shown::Same),
        (Some(base), Some(taken)) if base.id == taken.id => return not_shown(Shown::Same),
        (Some(base), Some(taken)) => {
            // With nit's diff settings, as the review's own patch is written.
            let asked = [base.id.as_str(), taken.id.as_str()];
            let patch = git::stdout(root, git::PATCH.into_iter().chain(asked)).await;
            patch.and_then(|p| String::from_utf8(p).ok())
        }
        // The taken made the file, or took it away: all its lines, or all it had.
        _ => {
            let whole = match has {
                Some(has) => Some(has),
                None => read_blob(base).await.ok().flatten(),
            };
            whole
                .filter(|b| !b.contains(&0))
                .and_then(|b| String::from_utf8(b).ok())
                .map(|text| one_sided(&text, taken.is_some()))
        }
    };
    match patch {
        Some(patch) if patch.len() > MOST_PATCH => not_shown(Shown::Big),
        Some(patch) if patch.contains("\n@@ ") => Version {
            size,
            shown: Shown::Lines,
            patch: Some(patch),
        },
        _ => not_shown(Shown::Binary),
    }
}

/// The bytes a side has of an unmerged path: a picture, for the page to show.
pub async fn side_bytes(root: &Path, path: &Unmerged, ours: bool) -> Option<Vec<u8>> {
    let stage = path.stages[if ours { 1 } else { 2 }].as_ref()?;
    if stage.mode == LINK {
        return None;
    }
    let (root, id) = (root.to_owned(), stage.id.clone());
    tokio::task::spawn_blocking(move || git::blob_by_id(&root, &id))
        .await
        .ok()
        .flatten()
}

async fn seen(root: &Path, path: &str) -> String {
    let Ok(file) = git::safe_path(root, path) else {
        return String::new();
    };
    tokio::fs::read(file)
        .await
        .map_or_default(|bytes| format!("{:x}", Sha1::digest(bytes)))
}

/// One unmerged path, read for the page. A `generated` one is not merged or parsed: a tool
/// writes it, so its lines are nobody's to choose between.
pub async fn file(root: &Path, op: &Operation, path: &Unmerged, generated: bool) -> File {
    let name = path.path.as_str();
    let chunks = if generated {
        None
    } else {
        merged(root, path).await
    };
    let rules = match &chunks {
        Some(chunks) => ruled(root, path, Arc::clone(chunks)).await,
        None => Arc::default(),
    };
    let versions = if chunks.is_none() {
        let [base, ours, theirs] = path.stages.each_ref().map(Option::as_ref);
        let (ours, theirs) = tokio::join!(version(root, base, ours), version(root, base, theirs));
        Some([ours, theirs])
    } else {
        None
    };
    let not = |other: &str| format!("^{other}");
    File {
        chunks,
        versions,
        rules,
        seen: seen(root, name).await,
        last: [
            label(root, &["HEAD", &not(op.kind.theirs_ref()), "--", name]).await,
            label(root, &[op.kind.theirs_ref(), &not("HEAD"), "--", name]).await,
        ],
    }
}

/// A path as it was before nit first wrote it: enough to put it back.
#[derive(Serialize, Deserialize)]
struct Saved {
    /// The operation it belongs to ([`Operation::id`]).
    op: String,
    path: String,
    stages: Vec<(u8, Stage)>,
    /// The working file; `None` when there was none.
    file: Option<Vec<u8>>,
    /// For a generated file resolved by taking a side: the working file right after. While
    /// the file is still that, the tool that makes it has not run.
    #[serde(default)]
    taken: Option<String>,
}

/// A path nit resolved in this operation, which it can put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub path: String,
    /// For a generated file a side was taken of: how far it is from being made again.
    pub made: Option<Made>,
}

/// How far a generated file a side was taken of is from being made again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Made {
    /// The file is the side taken: the tool that makes it has not run.
    Stale,
    /// It changed, and the index doesn't have the change.
    Unstaged,
    Done,
}

async fn saved_dir(root: &Path) -> PathBuf {
    git_dir(root).await.join("nit-resolve")
}

fn saved_name(path: &str) -> String {
    format!("{:x}.json", Sha1::digest(path))
}

/// Said by every step when git is no longer in the middle of the operation.
const ENDED: &str = "The merge ended outside nit.";

/// The operation under way, and what nit saved of `path` in it: `None` when nit has not written
/// it in this operation. A record of an earlier operation is never answered, so a step can't
/// resume an old merge's answers.
async fn saved_now(root: &Path, path: &str) -> Result<(Operation, Option<Saved>), &'static str> {
    let op = operation(root).await.ok_or(ENDED)?;
    let saved = read_saved(root, path).await.filter(|s| s.op == op.id);
    Ok((op, saved))
}

async fn read_saved(root: &Path, path: &str) -> Option<Saved> {
    let bytes = tokio::fs::read(saved_dir(root).await.join(saved_name(path)))
        .await
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Whether the working file has what the index does not.
async fn is_unstaged(root: &Path, path: &str) -> bool {
    let changed = ["diff", "--name-only", "--", path];
    !git::out(root, changed).await.is_empty()
}

/// The paths nit resolved in this operation. Records of an operation that has ended are
/// removed.
pub async fn resolved(root: &Path, op: Option<&Operation>) -> Vec<Resolved> {
    let dir = saved_dir(root).await;
    let Some(op) = op else {
        let _ = tokio::fs::remove_dir_all(dir).await;
        return Vec::new();
    };
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let saved = tokio::fs::read(entry.path()).await.ok();
        match saved.and_then(|b| serde_json::from_slice::<Saved>(&b).ok()) {
            Some(saved) if saved.op == op.id => {
                let made = match &saved.taken {
                    None => None,
                    Some(taken) if *taken == seen(root, &saved.path).await => Some(Made::Stale),
                    Some(_) => {
                        let unstaged = is_unstaged(root, &saved.path).await;
                        Some(if unstaged { Made::Unstaged } else { Made::Done })
                    }
                };
                paths.push(Resolved {
                    path: saved.path,
                    made,
                });
            }
            _ => {
                let _ = tokio::fs::remove_file(entry.path()).await;
            }
        }
    }
    paths.sort_by(|a, b| a.path.cmp(&b.path));
    paths
}

use git::write_file as write;

async fn git_ok(root: &Path, args: &[&str]) -> Result<(), String> {
    git::checked(root, args)
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Resolves `path`: writes the result (or takes a side, or deletes) and stages it. `seen` is
/// the working file as the page last read it; a file that changed since is left alone. A side
/// taken of a `generated` file is remembered, so the file is known stale until it is made again.
///
/// # Errors
/// With what to tell the reader, when nothing was written.
pub async fn resolve(
    root: &Path,
    path: &str,
    take: Take,
    seen_before: &str,
    generated: bool,
) -> Result<(), String> {
    let (op, saved) = saved_now(root, path).await?;
    let entry = unmerged(root)
        .await
        .into_iter()
        .find(|p| p.path == path)
        .ok_or("This file is no longer in conflict.")?;
    let file = git::safe_path(root, path).map_err(|e| e.to_string())?;
    if seen(root, path).await != seen_before {
        return Err("The file changed since it was read. Nothing was written.".to_owned());
    }
    // Asked before anything is kept: a side that isn't there resolves nothing.
    let side = |n: usize, flag: &'static str| {
        let has = entry.stages.get(n).is_some_and(Option::is_some);
        has.then_some(flag)
            .ok_or("That side does not have this file.")
    };
    let link = entry.stages.iter().flatten().any(|s| s.mode == LINK);
    let flag = match take {
        Take::Ours => side(1, "--ours")?,
        Take::Theirs => side(2, "--theirs")?,
        // Written as text, a link's result would go to the file the link names.
        Take::Text(_) if link => return Err("This is a link: take one side of it.".to_owned()),
        Take::Text(_) | Take::Delete => "",
    };
    // Before the first write: what "start over" puts back.
    let record = saved_dir(root).await.join(saved_name(path));
    let save = async |saved: &Saved| {
        let bytes = serde_json::to_vec(saved).map_err(|e| e.to_string())?;
        write(&record, &bytes).await.map_err(|e| e.to_string())
    };
    let first = saved.is_none();
    if first {
        let saved = Saved {
            op: op.id,
            path: path.to_owned(),
            stages: (1..)
                .zip(entry.stages.clone())
                .filter_map(|(n, stage)| Some((n, stage?)))
                .collect(),
            file: tokio::fs::read(&file).await.ok(),
            taken: None,
        };
        save(&saved).await?;
    }
    let (a_side, delete) = (!flag.is_empty(), matches!(take, Take::Delete));
    let written = match take {
        Take::Text(text) => write(&file, text.as_bytes())
            .await
            .map_err(|e| e.to_string()),
        Take::Ours | Take::Theirs => git_ok(root, &["checkout", flag, "--", path]).await,
        Take::Delete => git_ok(root, &["rm", "-q", "--", path]).await,
    };
    if let Err(why) = written {
        // Nothing was written: a record made just now has nothing to put back.
        if first {
            let _ = tokio::fs::remove_file(&record).await;
        }
        return Err(why);
    }
    if delete {
        return Ok(());
    }
    git_ok(root, &["add", "--", path]).await?;
    if let Some(mut saved) = read_saved(root, path).await.filter(|_| generated && a_side) {
        saved.taken = Some(seen(root, path).await);
        save(&saved).await?;
    }
    Ok(())
}

/// Stages `path` as it is now: for a generated file made again after nit resolved it.
///
/// # Errors
/// With what to tell the reader, when nothing was staged.
pub async fn stage(root: &Path, path: &str) -> Result<(), String> {
    let (_, saved) = saved_now(root, path).await?;
    saved.ok_or("nit did not resolve this file.")?;
    git::safe_path(root, path).map_err(|e| e.to_string())?;
    git_ok(root, &["add", "--", path]).await
}

/// The sides a path nit resolved in this operation had while in conflict.
pub async fn sides_before(root: &Path, path: &str) -> Option<Unmerged> {
    let saved = saved_now(root, path).await.ok()?.1?;
    let stage = |n: u8| {
        let mut stages = saved.stages.iter();
        stages.find(|(at, _)| *at == n).map(|(_, s)| s.clone())
    };
    Some(Unmerged {
        path: path.to_owned(),
        stages: [stage(1), stage(2), stage(3)],
    })
}

/// The result of a path nit resolved.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "StagedFile")
)]
pub struct Staged {
    /// The result's blob; empty when the result deletes the path.
    pub id: String,
    /// What it changes on each side: ours, theirs.
    pub versions: [Version; 2],
}

/// The result of a path nit resolved, against each side: as staged, or as the tool wrote it
/// for a generated file made again and not staged yet.
///
/// # Errors
/// With what to tell the reader, when nit resolved no such path in this operation.
pub async fn staged(root: &Path, path: &str) -> Result<Staged, String> {
    let before = sides_before(root, path).await;
    let [_, ours, theirs] = before.ok_or("nit did not resolve this file.")?.stages;
    // "mode id stage\tpath": no line at all for a path the result deletes.
    let listed = git::out(root, ["ls-files", "--stage", "--", path]).await;
    let mut entry = listed.split_whitespace().map(str::to_owned);
    let mut result = entry
        .next()
        .zip(entry.next())
        .map(|(mode, id)| Stage { mode, id });
    let saved = read_saved(root, path).await;
    if saved.is_some_and(|s| s.taken.is_some()) && is_unstaged(root, path).await {
        // Written as a blob, as `git add` would, with the index left as it is.
        let id = git::out(root, ["hash-object", "-w", "--", path]).await;
        let mode = result.map_or_else(|| "100644".to_owned(), |r| r.mode);
        result = (!id.is_empty()).then_some(Stage { mode, id });
    }
    let (ours, theirs) = tokio::join!(
        version(root, ours.as_ref(), result.as_ref()),
        version(root, theirs.as_ref(), result.as_ref())
    );
    Ok(Staged {
        id: result.map_or_default(|r| r.id),
        versions: [ours, theirs],
    })
}

/// Starts merging `base` into the branch checked out, stopped before its commit: with
/// conflicts where git stops on its own, and without them too, so the commit stays the
/// reader's. Only from a clean checkout on a branch, so `git merge --abort` puts back
/// everything there was.
///
/// # Errors
/// With what to tell the reader, when no merge was started.
pub async fn start_merge(root: &Path, base: &str) -> Result<(), String> {
    if operation(root).await.is_some() {
        return Err("git is already in the middle of a merge or rebase here.".into());
    }
    if git::out(root, ["symbolic-ref", "-q", "HEAD"])
        .await
        .is_empty()
    {
        return Err("No branch is checked out here. Check one out, then merge.".into());
    }
    let changed = git::out(root, ["status", "--porcelain", "--untracked-files=no"]).await;
    if !changed.is_empty() {
        return Err(
            "This checkout has changes that aren't committed. Commit or stash them, then merge."
                .into(),
        );
    }
    let out = git::run(root, ["merge", "--no-commit", "--no-ff", base])
        .await
        .ok_or("git could not be started.")?;
    // git exits with an error when it stops on conflicts: the merge under way is what tells.
    if operation(root).await.is_some() {
        return Ok(());
    }
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    Err(match (out.status.success(), said(&out.stderr)) {
        (true, _) => format!("Nothing to merge: the branch already has {base}."),
        (false, why) if why.is_empty() => said(&out.stdout),
        (false, why) => why,
    })
}

/// Ends the merge under way and puts the checkout back as it was before it (`git merge --abort`).
///
/// # Errors
/// With what to tell the reader, when the merge goes on.
pub async fn abort_merge(root: &Path) -> Result<(), String> {
    match operation(root).await {
        Some(op) if op.kind == OperationKind::Merge => git_ok(root, &["merge", "--abort"]).await,
        Some(_) => Err("This is not a merge: end it from the terminal.".into()),
        None => Err(ENDED.into()),
    }
}

/// Puts `path` back as it was before nit first wrote it: its stages and its working file.
///
/// # Errors
/// With what to tell the reader, when nothing was changed.
pub async fn start_over(root: &Path, path: &str) -> Result<(), String> {
    let saved = saved_now(root, path)
        .await?
        .1
        .ok_or("nit has no earlier state of this file.")?;
    let file = git::safe_path(root, path).map_err(|e| e.to_string())?;
    // The path out of the index, then each stage back in.
    let none = "0".repeat(saved.stages.first().map_or(40, |(_, s)| s.id.len()));
    let mut input = format!("0 {none}\t{path}\0");
    for (n, stage) in &saved.stages {
        let _ = write!(input, "{} {} {n}\t{path}\0", stage.mode, stage.id);
    }
    let args = ["update-index", "-z", "--index-info"];
    if git::with_input(root, args, input.as_bytes())
        .await
        .is_none()
    {
        return Err("git could not put the file's sides back.".to_owned());
    }
    match &saved.file {
        Some(bytes) => write(&file, bytes).await.map_err(|e| e.to_string())?,
        None => {
            let _ = tokio::fs::remove_file(&file).await;
        }
    }
    let _ = tokio::fs::remove_file(saved_dir(root).await.join(saved_name(path))).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::categories;
    use crate::git::tests::git_succeeds as git;
    use nit_app::conf::settings::Files;
    use nit_app::types::FileCategory;

    /// Commits `base` on `main`, then `theirs` on a branch `side` and `ours` on `main`, each a
    /// subject and what it writes, and merges `side` into `main`: the merge stops on conflicts.
    fn stopped_merge(root: &Path, steps: [(&str, &dyn Fn()); 3]) {
        assert!(git(root, &["init", "-q", "-b", "main"]));
        // nit's own `git merge` needs a name too, and the machine may have none.
        git(root, &["config", "user.name", "t"]);
        git(root, &["config", "user.email", "t@t"]);
        let [base, theirs, ours] = steps;
        let commit = |(subject, write): (&str, &dyn Fn())| {
            write();
            git(root, &["add", "-A"]);
            git(root, &["commit", "-qm", subject]);
        };
        commit(base);
        git(root, &["checkout", "-qb", "side"]);
        commit(theirs);
        git(root, &["checkout", "-q", "main"]);
        commit(ours);
        assert!(!git(root, &["merge", "-q", "side"]), "the merge conflicts");
    }

    /// A merge of `side` into `main` stopped on two paths: `a.rs` changed both ways, and
    /// `gone.txt` changed on main and deleted on the side.
    fn conflicted() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        let b = |n: u8| format!("fn a() {{}}\nfn b() -> u8 {{\n    {n}\n}}\nfn c() {{}}\n");
        stopped_merge(
            root,
            [
                ("base", &|| {
                    write("a.rs", &b(1));
                    write("gone.txt", "one\n");
                }),
                ("theirs: three", &|| {
                    write("a.rs", &b(3));
                    std::fs::remove_file(root.join("gone.txt")).unwrap();
                }),
                ("ours: two", &|| {
                    write("a.rs", &b(2));
                    write("gone.txt", "two\n");
                }),
            ],
        );
        dir
    }

    #[tokio::test]
    async fn a_merge_starts_stopped_before_its_commit_and_aborts_to_how_it_was() {
        let dir = conflicted();
        let root = dir.path();
        // Already in a merge: no second one.
        assert!(start_merge(root, "side").await.is_err());
        abort_merge(root).await.unwrap();
        assert!(operation(root).await.is_none());
        assert!(abort_merge(root).await.is_err());
        let head = git::out(root, ["rev-parse", "HEAD"]).await;
        let clean = || git::out(root, ["status", "--porcelain"]);

        // Changes not committed: nothing is started, and they stay.
        std::fs::write(root.join("a.rs"), "mine\n").unwrap();
        assert!(start_merge(root, "side")
            .await
            .unwrap_err()
            .contains("aren't committed"));
        assert!(operation(root).await.is_none());
        assert_eq!(
            std::fs::read_to_string(root.join("a.rs")).unwrap(),
            "mine\n"
        );
        git(root, &["checkout", "-q", "a.rs"]);

        // With conflicts it stops where git does, and aborting puts everything back.
        start_merge(root, "side").await.unwrap();
        assert_eq!(operation(root).await.unwrap().kind, OperationKind::Merge);
        assert_eq!(unmerged(root).await.len(), 2);
        abort_merge(root).await.unwrap();
        assert_eq!(clean().await, "");
        assert_eq!(git::out(root, ["rev-parse", "HEAD"]).await, head);

        // Without conflicts it still stops before the commit: that one is the reader's.
        git(root, &["checkout", "-qb", "apart", "main~1"]);
        std::fs::write(root.join("new.txt"), "new\n").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "apart"]);
        git(root, &["checkout", "-q", "main"]);
        start_merge(root, "apart").await.unwrap();
        assert!(operation(root).await.is_some());
        assert_eq!(git::out(root, ["rev-parse", "HEAD"]).await, head);
        abort_merge(root).await.unwrap();
        assert_eq!(clean().await, "");

        // Nothing new on the base, and no branch checked out: said, not started.
        assert!(start_merge(root, "main~1")
            .await
            .unwrap_err()
            .starts_with("Nothing to merge"));
        git(root, &["checkout", "-q", "--detach"]);
        assert!(start_merge(root, "side")
            .await
            .unwrap_err()
            .contains("No branch"));
    }

    #[tokio::test]
    async fn a_stopped_merge_is_read_resolved_and_put_back() {
        let dir = conflicted();
        let root = dir.path();
        let op = operation(root).await.unwrap();
        assert_eq!(
            (op.kind, op.ours.name.as_str(), op.theirs.name.as_str()),
            (OperationKind::Merge, "main", "side")
        );
        assert_eq!(op.theirs.subject, "theirs: three");

        let paths = unmerged(root).await;
        let kinds: Vec<_> = paths.iter().map(|p| (p.path.as_str(), p.kind())).collect();
        assert_eq!(
            kinds,
            [
                ("a.rs", UnmergedKind::BothModified),
                ("gone.txt", UnmergedKind::DeletedByThem)
            ]
        );
        let a = file(root, &op, &paths[0], false).await;
        let conflict = Chunk::Conflict {
            base: "    1\n".into(),
            ours: "    2\n".into(),
            theirs: "    3\n".into(),
            lines: [3, 3, 3],
        };
        assert_eq!(a.chunks.as_ref().map(|c| &c[1]), Some(&conflict));
        assert_eq!(
            a.last.map(|l| l.map(|l| l.subject)),
            [Some("ours: two".into()), Some("theirs: three".into())]
        );
        // Taken whole: main's change to it, and the lines the side took away.
        let gone = file(root, &op, &paths[1], false).await;
        assert!(gone.chunks.is_none());
        let [kept, deleted] = gone.versions.unwrap();
        assert_eq!((kept.size, kept.shown), (Some(4), Shown::Lines));
        assert!(kept.patch.unwrap().ends_with("\n-one\n+two\n"));
        assert_eq!((deleted.size, deleted.shown), (None, Shown::Lines));
        assert!(deleted.patch.unwrap().ends_with("@@ -1,1 +0,0 @@\n-one\n"));

        // A result with a marker left does not parse; two declarations of one name are named.
        let marked = "fn a() {}\n<<<<<<< HEAD\nfn c() {}\n";
        assert_eq!(check(root, &paths[0], marked).syntax, Some(2));
        let twice = "fn a() {}\nfn b() -> u8 {\n    2\n}\nfn b() -> u8 {\n    3\n}\nfn c() {}\n";
        assert_eq!(check(root, &paths[0], twice).duplicates, ["b"]);

        // A file that changed since it was read is left alone.
        let result = "fn a() {}\nfn b() -> u8 {\n    5\n}\nfn c() {}\n";
        let stale = resolve(root, "a.rs", Take::Text(result.into()), "old", false).await;
        assert!(stale.is_err());
        let before = std::fs::read_to_string(root.join("a.rs")).unwrap();
        assert!(before.contains("<<<<<<<"));

        resolve(root, "a.rs", Take::Text(result.into()), &a.seen, false)
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(root.join("a.rs")).unwrap(), result);
        let left: Vec<_> = unmerged(root).await.into_iter().map(|p| p.path).collect();
        assert_eq!(left, ["gone.txt"]);
        let by_nit = resolved(root, Some(&op)).await;
        let by_nit: Vec<_> = by_nit.iter().map(|r| (r.path.as_str(), r.made)).collect();
        assert_eq!(by_nit, [("a.rs", None)]);
        // The result against each side, and only of what nit resolved.
        let [ours, theirs] = staged(root, "a.rs").await.unwrap().versions;
        assert!(ours.patch.unwrap().contains("\n-    2\n+    5\n"));
        assert!(theirs.patch.unwrap().contains("\n-    3\n+    5\n"));
        assert!(staged(root, "gone.txt").await.is_err());

        // Put back: in conflict again, with the file git left.
        start_over(root, "a.rs").await.unwrap();
        assert_eq!(unmerged(root).await, paths);
        assert_eq!(std::fs::read_to_string(root.join("a.rs")).unwrap(), before);
        assert_eq!(resolved(root, Some(&op)).await, []);

        // One side, and a delete.
        let seen_gone = seen(root, "gone.txt").await;
        resolve(root, "a.rs", Take::Theirs, &a.seen, false)
            .await
            .unwrap();
        assert!(std::fs::read_to_string(root.join("a.rs"))
            .unwrap()
            .contains("    3\n"));
        assert!(resolve(root, "gone.txt", Take::Theirs, &seen_gone, false)
            .await
            .is_err());
        // A side that isn't there resolved nothing: nit has nothing of that path to put back.
        let by_nit = resolved(root, Some(&op)).await;
        let by_nit: Vec<_> = by_nit.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(by_nit, ["a.rs"]);
        resolve(root, "gone.txt", Take::Delete, &seen_gone, false)
            .await
            .unwrap();
        assert!(!root.join("gone.txt").exists());
        assert_eq!(unmerged(root).await, []);
        // The merge is still for the reader to finish.
        assert!(operation(root).await.is_some());
    }

    /// `git am -3` stops on a conflict with no commit that names the patch: each step still
    /// has an identity of its own, so a record kept of one patch isn't used for the next.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_in_conflict_takes_a_side_and_its_target_is_never_written() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let link = |to: &str| {
            let _ = std::fs::remove_file(root.join("l"));
            symlink(to, root.join("l")).unwrap();
        };
        let base = || {
            for name in ["a", "b", "c"] {
                std::fs::write(root.join(name), format!("{name}\n")).unwrap();
            }
            link("a");
        };
        stopped_merge(
            root,
            [
                ("base", &base),
                ("theirs", &|| link("c")),
                ("ours", &|| link("b")),
            ],
        );

        let op = operation(root).await.unwrap();
        let paths = unmerged(root).await;
        let l = paths.iter().find(|p| p.path == "l").unwrap();
        let read = file(root, &op, l, false).await;
        assert!(read.chunks.is_none());
        let wrote = resolve(root, "l", Take::Text("x\n".into()), &read.seen, false).await;
        assert!(wrote.is_err());
        for name in ["a", "b", "c"] {
            let text = std::fs::read_to_string(root.join(name)).unwrap();
            assert_eq!(text, format!("{name}\n"));
        }
        resolve(root, "l", Take::Theirs, &read.seen, false)
            .await
            .unwrap();
        assert_eq!(std::fs::read_link(root.join("l")).unwrap(), Path::new("c"));
    }

    #[tokio::test]
    async fn a_stopped_git_am_names_its_step() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let root = root.as_path();
        let write = |text: &str| std::fs::write(root.join("a.txt"), text).unwrap();
        assert!(git(root, &["init", "-q", "-b", "main"]));
        write("one\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "base"]);
        git(root, &["checkout", "-qb", "side"]);
        write("theirs\n");
        git(root, &["commit", "-qam", "theirs"]);
        let patches = dir.path().to_str().unwrap();
        assert!(git(root, &["format-patch", "-q", "-1", "-o", patches]));
        git(root, &["checkout", "-q", "main"]);
        write("ours\n");
        git(root, &["commit", "-qam", "ours"]);
        let patch = dir.path().join("0001-theirs.patch");
        assert!(
            !git(root, &["am", "-3", patch.to_str().unwrap()]),
            "the patch conflicts"
        );

        let op = operation(root).await.unwrap();
        let head = git::head(root).await;
        assert_eq!(op.id, format!("patch 1 onto {head}"));
        assert_eq!(unmerged(root).await.len(), 1);
    }

    /// A path is a file's name to git, never a pattern: `[id]` in a route's folder must not
    /// reach the files of `i` and `d` beside it.
    #[tokio::test]
    async fn a_path_with_brackets_is_resolved_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, text: &str| {
            let file = root.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
        let (route, beside) = ("app/[id]/page.txt", "app/i/page.txt");
        let base = || {
            write(route, "base\n");
            write(beside, "beside\n");
        };
        stopped_merge(
            root,
            [
                ("base", &base),
                ("theirs", &|| write(route, "theirs\n")),
                ("ours", &|| write(route, "ours\n")),
            ],
        );
        // Your own edit to the file beside it, not staged.
        write(beside, "mine\n");

        let seen_route = seen(root, route).await;
        resolve(root, route, Take::Ours, &seen_route, false)
            .await
            .unwrap();
        assert_eq!(read(route), "ours\n");
        assert_eq!(
            read(beside),
            "mine\n",
            "the file beside it is not checked out"
        );
        let in_index = git::out(root, ["diff", "--cached", "--name-only"]).await;
        assert!(!in_index.contains(beside), "nor staged: {in_index}");
        start_over(root, route).await.unwrap();
        let seen_route = seen(root, route).await;
        resolve(root, route, Take::Delete, &seen_route, false)
            .await
            .unwrap();
        assert!(!root.join(route).exists());
        assert_eq!(read(beside), "mine\n", "nor removed");
        let [ours, _] = staged(root, route).await.unwrap().versions;
        assert_eq!((ours.size, ours.shown), (None, Shown::Lines));
    }

    /// A file a tool writes is not merged: a side is taken, and it is stale until made again.
    #[tokio::test]
    async fn a_generated_file_takes_a_side_and_is_stale_until_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let name = "package-lock.json";
        let lock = |hash: &str| {
            std::fs::write(root.join(name), format!("{{\n  \"hash\": \"{hash}\"\n}}\n")).unwrap();
        };
        stopped_merge(
            root,
            [
                ("base", &|| lock("base")),
                ("theirs", &|| lock("theirs")),
                ("ours", &|| lock("ours")),
            ],
        );
        let op = operation(root).await.unwrap();
        let paths = unmerged(root).await;

        // The review's own answer for what a tool writes, and nothing of it is merged.
        let kinds = categories::categorize(root, &[name.to_owned()], &Files::default()).await;
        assert_eq!(kinds.get(name), Some(&FileCategory::Generated));
        let read = file(root, &op, &paths[0], true).await;
        assert!(read.chunks.is_none() && read.rules.is_empty());
        let conflicted = std::fs::read(root.join(name)).unwrap();

        resolve(root, name, Take::Theirs, &read.seen, true)
            .await
            .unwrap();
        let made = async || {
            let by_nit = resolved(root, Some(&op)).await;
            by_nit.into_iter().map(|r| r.made).collect::<Vec<_>>()
        };
        assert_eq!(made().await, [Some(Made::Stale)]);
        let shown = staged(root, name).await.unwrap().versions.map(|v| v.shown);
        assert_eq!(
            shown,
            [Shown::Lines, Shown::Same],
            "the side taken is the result"
        );
        // The tool ran: the file is new, and the index does not have it yet.
        lock("made again");
        assert_eq!(made().await, [Some(Made::Unstaged)]);
        let written = staged(root, name).await.unwrap();
        let shown = written.versions.map(|v| v.patch.unwrap_or_default());
        assert!(
            shown.iter().all(|patch| patch.contains("made again")),
            "what the tool wrote is the result, before it is staged"
        );
        let index = git::out(root, ["show", &format!(":{name}")]).await;
        assert!(!index.contains("made again"), "looking stages nothing");
        stage(root, name).await.unwrap();
        assert_eq!(made().await, [Some(Made::Done)]);
        assert_eq!(
            git::out(root, ["status", "--porcelain"]).await,
            "M  package-lock.json"
        );
        // Only what nit resolved is nit's to stage.
        assert!(stage(root, "other.txt").await.is_err());

        // And still nit's to put back.
        start_over(root, name).await.unwrap();
        assert_eq!(unmerged(root).await, paths);
        assert_eq!(std::fs::read(root.join(name)).unwrap(), conflicted);
    }
}
