//! What changed: one file's diff by syntax (formatting and moved blocks set aside, a migration's
//! restated functions against the ones they replace), or the whole change by importance.

use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use nit_code::patch::{FileDiff, FileDiffs, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::plan::Ask;
use super::text::{capped, typed, Said, MOST_DIFF};
use super::{Engine, Question, Toolset};

/// The change, file by file: `diff`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Diff {
    /// With no `at`, every file the change touches, in the order to read them (migrations and
    /// the files impact lists first, tests and docs last), without their changes; with `at`, the
    /// files asked for, each with its changes.
    pub files: Vec<FileChange>,
}

/// One file of the change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    /// "changed", "new", "deleted" or "renamed"; "unchanged" for a file the change doesn't touch.
    pub status: String,
    /// The path a renamed file had.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub from: Option<String>,
    /// How many lines it adds and removes.
    pub added: usize,
    pub removed: usize,
    /// Asked for by `at`: its changes, hunk by hunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub hunks: Option<Vec<Hunk>>,
    /// Asked for by `at`: blocks that only moved, unchanged, which the hunks leave out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub moves: Option<Vec<Moved>>,
    /// Asked for by `at`, in a migration: the SQL functions and views it restates.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub restated: Option<Vec<Restated>>,
    /// nit compared it by syntax: formatting and moved blocks are set aside, and the tokens
    /// that changed marked. Else every changed line is in its hunks as it is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional = nullable))]
    pub by_syntax: bool,
}

/// One hunk of a file's diff.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Hunk {
    /// Its first and last line in the file as it is now.
    pub start: u64,
    pub end: u64,
    /// The kinds of formatting its other changes only are: "layout", "commas", "imports",
    /// "formatting".
    pub formatting: Vec<String>,
    /// Its real changes, each one's removed lines then its added ones, moved lines left out.
    pub lines: Vec<ChangedLine>,
}

/// A line a hunk removes or adds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct ChangedLine {
    /// It is added; else removed.
    pub added: bool,
    /// Its number in the file as it is now when added, as it was when removed.
    pub line: u64,
    pub text: String,
    /// The tokens that changed, as `[column, length]` in UTF-16 units; none when the whole line
    /// did, or nit can't tell.
    pub tokens: Vec<[u64; 2]>,
}

/// A block that only moved: its first and last line before, and after.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Moved {
    pub from: [u64; 2],
    pub to: [u64; 2],
}

/// A SQL function or view a migration restates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Restated {
    pub name: String,
    /// Its first and last line in the migration.
    pub line: u64,
    pub end: Option<u64>,
    /// The definition it replaces; none when it is new.
    pub earlier: Option<Earlier>,
    /// A definition dated after this file overrides it: where that one ran, this one doesn't
    /// take effect, and `diff` is against that one.
    pub overridden: bool,
    /// The lines that differ from `earlier`, as a diff (old line numbers -, new +); empty when
    /// it restates it unchanged.
    pub diff: String,
    /// How many more lines of difference there are than `diff` shows.
    pub cut: u64,
}

/// Where a definition is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Earlier {
    pub path: String,
    pub line: u64,
}

impl FileChange {
    /// A file of the patch, by what it adds and removes, its changes not read.
    fn of(file: &FileDiff) -> Self {
        let (mut added, mut removed) = (0, 0);
        for c in file.changes() {
            added += c.change.additions as usize;
            removed += c.change.deletions as usize;
        }
        Self {
            path: file.name.clone(),
            status: match file.kind {
                Kind::Change => "changed",
                Kind::New => "new",
                Kind::Deleted => "deleted",
                Kind::RenamePure | Kind::RenameChanged => "renamed",
            }
            .to_owned(),
            from: file.prev_name.clone(),
            added,
            removed,
            ..Self::default()
        }
    }

    /// A path the change doesn't touch.
    fn unchanged(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            status: "unchanged".to_owned(),
            ..Self::default()
        }
    }

    /// A file of the patch with its changes, by syntax when nit has its token diff `diff`
    /// (null when it hasn't), and what it restates.
    fn read(file: &FileDiff, diff: &Value, restated: Vec<Restated>) -> Self {
        let by_syntax = diff["noise"].is_array();
        let moves: Vec<Moved> = diff["moves"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let n = |k: &str, i: usize| m[k][i].as_u64();
                Some(Moved {
                    from: [n("old", 0)?, n("old", 1)?],
                    to: [n("new", 0)?, n("new", 1)?],
                })
            })
            .collect();
        let syntax = Syntax {
            file,
            diff,
            moves: &moves,
        };
        let hunks = (0..file.hunks.len()).map(|h| syntax.hunk(h)).collect();
        Self {
            hunks: Some(hunks),
            moves: Some(moves),
            restated: Some(restated),
            by_syntax,
            ..Self::of(file)
        }
    }
}

/// How many lines a hunk's text adds and removes, its `+++` and `---` headers left out.
pub(super) fn changed_lines(diff: &str) -> (usize, usize) {
    let (mut added, mut removed) = (0, 0);
    for line in diff.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            removed += 1;
        }
    }
    (added, removed)
}

/// The patches a file's diff is read from, each cut into its files once: the review's as it is
/// now, and the one the run was given (the same for the standing tools).
struct Parts<'a> {
    now: FileDiffs<'a>,
    given: FileDiffs<'a>,
    nothing_given: bool,
}

impl<'a> Parts<'a> {
    fn new(now: &'a str, given: &'a str) -> Self {
        Self {
            now: FileDiffs::new(now),
            given: FileDiffs::new(given),
            nothing_given: given.trim().is_empty(),
        }
    }
}

/// One changed file as `diff` shows it, read from the review's patch as it is now: by syntax,
/// else the plain diff of the patch the run was given.
pub(super) async fn file(tools: &Toolset, ask: &Ask<'_>, path: &str) -> Result<Said, String> {
    let now = ask.engine.patch().await;
    let given = tools.patch(ask.engine.as_ref()).await;
    file_in(ask, path, &Parts::new(&now, &given)).await
}

/// [`file`], its patches already cut.
async fn file_in(ask: &Ask<'_>, path: &str, parts: &Parts<'_>) -> Result<Said, String> {
    let by_syntax = Question::TokenDiff {
        path: path.to_owned(),
    };
    let mut diff = ask.intel(by_syntax).await?;
    let changes = parts.now.of(path);
    // A change that only adds lines, or only removes them (a new or deleted file too), has
    // nothing to compare by token: no hunk only reformats and no block moved, so every change
    // is real.
    if diff.is_null() && !changes.trim().is_empty() {
        diff = json!({"noise": [], "moves": [], "additions": {}, "deletions": {}});
    }
    // A migration's restated functions: an empty list for any other file. First: a new
    // migration's added lines would push them past what one answer holds.
    let restated: Vec<Restated> = typed(
        &ask.intel(Question::Restated {
            path: path.to_owned(),
        })
        .await?,
    );
    let Some(file) = nit_code::patch::parse(changes).pop() else {
        // Not in the change as it is now: the patch the run was given, as it is.
        let said = restatements(&restated);
        let text = if said.is_empty() {
            plain(ask.engine.as_ref(), path, parts)
        } else {
            format!("{said}nit can't compare {path} by syntax: it isn't changed, or nit has no grammar for it.")
        };
        let change = match nit_code::patch::parse(parts.given.of(path)).pop() {
            Some(given) => FileChange::read(&given, &Value::Null, restated),
            None => FileChange {
                restated: Some(restated),
                ..FileChange::unchanged(path)
            },
        };
        return Ok(Said::new(&change, text));
    };
    let change = FileChange::read(&file, &diff, restated);
    let text = file_answer(&file, changes, &change)
        .unwrap_or_else(|| plain(ask.engine.as_ref(), path, parts));
    Ok(Said::new(&change, text))
}

/// One file's raw diff in the patch the run was given, or why there is none.
fn plain(engine: &dyn Engine, path: &str, parts: &Parts<'_>) -> String {
    let diff = parts.given.of(path);
    if parts.nothing_given {
        no_change(engine)
    } else if diff.is_empty() {
        format!("{path} has no changes in this review.")
    } else {
        diff.to_owned()
    }
}

/// A changed file by syntax: a migration's restated functions first, then a new one's lines
/// outside them (not the copies again), or the rest by syntax. None when there is nothing to
/// say by syntax.
fn file_answer(file: &FileDiff, changes: &str, change: &FileChange) -> Option<String> {
    let restated = change.restated.as_deref().unwrap_or_default();
    let restatements = restatements(restated);
    if file.kind == Kind::New && restated_spans(restated).next().is_some() {
        return Some(restatements + &outside(file, restated));
    }
    match by_syntax(changes, change) {
        Some(said) => Some(restatements + &said),
        None if restatements.is_empty() => None,
        None => Some(format!(
            "{restatements}nit can't compare {} by syntax: it isn't changed, or nit has no grammar for it.",
            change.path
        )),
    }
}

/// A migration's restated SQL functions and views, each against the definition it replaces:
/// the lines that differ, or that it is new.
pub(super) fn restatements(restated: &[Restated]) -> String {
    let mut out = String::new();
    for r in restated {
        let (name, line) = (&r.name, r.line);
        let Some(earlier) = &r.earlier else {
            let _ = writeln!(out, "{name} (line {line}) is new: no earlier definition.\n");
            continue;
        };
        let at = format!("{}:{}", earlier.path, earlier.line);
        if r.overridden {
            let _ = writeln!(
                out,
                "Overridden: {at} defines {name} after this file, so this definition does not take effect where that one ran; the difference below is against that one."
            );
        }
        if r.diff.is_empty() {
            let _ = writeln!(out, "{name} (line {line}) restates {at} unchanged.\n");
            continue;
        }
        let unchanged = r.end.map_or_default(|end| {
            let length = (end + 1).saturating_sub(line);
            let n = length.saturating_sub(changed_lines(&r.diff).0 as u64);
            format!("; the other {n} lines are unchanged from {at}")
        });
        let _ = write!(
            out,
            "{name} (line {line}) against the definition it replaces, {at} (old line numbers -, new +{unchanged}):\n{}",
            r.diff
        );
        if r.cut > 0 {
            let _ = writeln!(out, "…{} more lines of difference: read both.", r.cut);
        }
        out.push('\n');
    }
    out
}

/// The lines of the definitions a migration restates: `(first, last)`.
fn restated_spans(restated: &[Restated]) -> impl Iterator<Item = (u64, u64)> + '_ {
    restated
        .iter()
        .filter(|r| r.earlier.is_some())
        .filter_map(|r| Some((r.line, r.end?)))
}

/// A new file's lines outside the definitions it restates, numbered, blank lines left out.
fn outside(file: &FileDiff, restated: &[Restated]) -> String {
    let spans: Vec<(u64, u64)> = restated_spans(restated).collect();
    let mut out = String::new();
    let mut last = 0;
    for (i, text) in file.addition_lines.iter().enumerate() {
        let n = i as u64 + 1;
        if text.trim().is_empty() || spans.iter().any(|(a, b)| (*a..=*b).contains(&n)) {
            continue;
        }
        if last > 0 && n != last + 1 {
            out.push('\n');
        }
        let _ = writeln!(out, "+{n}  {}", text.trim_end());
        last = n;
    }
    if out.is_empty() {
        "Nothing else in the file.\n".to_owned()
    } else {
        format!("The rest of the file, outside what it restates:\n{out}")
    }
}

/// The most changed lines a file's diff by syntax shows; past them, `read` has the rest.
const MOST_SHOWN: usize = 400;

/// A line with the token ranges `spans` (UTF-16 `[column, length]`, as the page takes them)
/// marked «so», when they don't cover the whole line.
fn marked(line: &str, ranges: &[[u64; 2]]) -> String {
    let width: u64 = line.encode_utf16().count().try_into().unwrap_or(u64::MAX);
    let whole = ranges.iter().map(|[_, n]| n).sum::<u64>()
        >= width.saturating_sub(
            line.encode_utf16()
                .take_while(|c| *c == u16::from(b' ') || *c == u16::from(b'\t'))
                .count() as u64,
        );
    if ranges.is_empty() || whole {
        return line.to_owned();
    }
    let (mut out, mut at) = (String::new(), 0u64);
    for c in line.chars() {
        if ranges.iter().any(|[s, _]| *s == at) {
            out.push('«');
        }
        out.push(c);
        at += c.len_utf16() as u64;
        if ranges.iter().any(|[s, n]| s + n == at && *n > 0) {
            out.push('»');
        }
    }
    out
}

/// One file's diff and nit's token diff of it, read hunk by hunk.
struct Syntax<'a> {
    file: &'a FileDiff,
    diff: &'a Value,
    moves: &'a [Moved],
}

impl Syntax<'_> {
    fn moved(&self, line: u64, added: bool) -> bool {
        self.moves.iter().any(|m| {
            let [first, last] = if added { m.to } else { m.from };
            (first..=last).contains(&line)
        })
    }

    /// Lines `from..from + n` of a side not in a moved block, with their index in the side's lines.
    fn lines(&self, added: bool, from: u32, n: u32, at: usize) -> Vec<ChangedLine> {
        let (side, text) = if added {
            ("additions", &self.file.addition_lines)
        } else {
            ("deletions", &self.file.deletion_lines)
        };
        (0..n as usize)
            .map(|i| (u64::from(from) + i as u64, at + i))
            .filter(|&(line, _)| !self.moved(line, added))
            .map(|(line, i)| ChangedLine {
                added,
                line,
                text: text.get(i).unwrap_or_default().to_owned(),
                tokens: self.diff[side][line.to_string()]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| Some([r[0].as_u64()?, r[1].as_u64()?]))
                    .collect(),
            })
            .collect()
    }

    /// Hunk `h`: its real lines, and the kinds of formatting it also had.
    fn hunk(&self, h: usize) -> Hunk {
        let kinds: Vec<Option<&'static str>> = self.diff["noise"][h]
            .as_array()
            .into_iter()
            .flatten()
            .map(|k| match k.as_str() {
                Some("layout") => Some("layout"),
                Some("commas") => Some("commas"),
                Some("imports") => Some("imports"),
                Some(_) => Some("formatting"),
                None => None,
            })
            .collect();
        let hunk = &self.file.hunks[h];
        let (start, end) = (hunk.addition_start, hunk.addition_start + hunk.new_lines());
        let mut said = Hunk {
            start: start.into(),
            end: end.saturating_sub(1).max(start).into(),
            ..Hunk::default()
        };
        for changed in self.file.changes_in(h) {
            let c = changed.change;
            match kinds.get(changed.index).copied().flatten() {
                Some(kind) if !said.formatting.iter().any(|f| f == kind) => {
                    said.formatting.push(kind.to_owned());
                }
                Some(_) => {}
                None => {
                    let removed =
                        self.lines(false, changed.old_line, c.deletions, c.deletion_index);
                    let added = self.lines(true, changed.new_line, c.additions, c.addition_index);
                    said.lines.extend(removed);
                    said.lines.extend(added);
                }
            }
        }
        said
    }
}

/// One file compared by syntax, spelled out: what to skip (hunks that only reformat, blocks
/// that only moved, from where to where), then the real changes with their lines, the tokens
/// that changed marked «so» and moved lines left out. `file_patch` is the file's diff. None when
/// nit didn't compare it by syntax.
fn by_syntax(file_patch: &str, change: &FileChange) -> Option<String> {
    let (true, Some(hunks), Some(moves)) = (change.by_syntax, &change.hunks, &change.moves) else {
        return None;
    };
    let (mut skip, mut real, mut real_hunks, mut shown) = (Vec::new(), String::new(), 0, 0);
    for (h, hunk) in hunks.iter().enumerate() {
        let mut body = String::new();
        for l in &hunk.lines {
            shown += 1;
            if shown <= MOST_SHOWN {
                let sign = if l.added { '+' } else { '-' };
                let _ = writeln!(body, "{:>5}{sign} {}", l.line, marked(&l.text, &l.tokens));
            }
        }
        let lines = format!("hunk {} (lines {}-{})", h + 1, hunk.start, hunk.end);
        if body.is_empty() && !hunk.formatting.is_empty() {
            skip.push(format!(
                "{lines}: formatting only ({})",
                hunk.formatting.join(", ")
            ));
        } else if !body.is_empty() {
            real_hunks += 1;
            let also = if hunk.formatting.is_empty() {
                String::new()
            } else {
                format!(", the rest formatting ({})", hunk.formatting.join(", "))
            };
            let _ = write!(real, "\n{lines}{also}:\n{body}");
        }
    }
    for m in moves {
        skip.push(format!(
            "lines {}-{} only moved, unchanged, to {}-{}",
            m.from[0], m.from[1], m.to[0], m.to[1]
        ));
    }
    // Nothing to set aside: the syntax view would only restate the diff, so the diff it is.
    if skip.is_empty() {
        return Some(file_patch.to_owned());
    }
    let mut out = format!(
        "{} by syntax: {real_hunks} of {} hunks change code.\n",
        change.path,
        hunks.len()
    );
    let _ = write!(
        out,
        "\nSkip, nothing real changed:\n- {}\n",
        skip.join("\n- ")
    );
    if real.is_empty() {
        out.push_str("\nNo real change: every hunk only reformats or moves code.\n");
    } else {
        let _ = write!(
            out,
            "\nReal changes (old line -, new line +, changed tokens «so»):{real}"
        );
    }
    if shown > MOST_SHOWN {
        let more = shown - MOST_SHOWN;
        let _ = writeln!(
            out,
            "(+{more} more changed lines: read them, path:start-end)"
        );
    }
    Some(out)
}

/// What every tool that reads the change says of a review with none: plainly, and how to point
/// the tools at one.
pub(super) fn no_change(engine: &dyn Engine) -> String {
    let (branch, base) = engine.scope();
    format!(
        "This review has no changes: {branch} has nothing {base} doesn't, so there is nothing to break. If you meant a pull request or another branch, review with a target points the tools at it."
    )
}

/// Whether `path` ends in `.ext`, whatever its letter case.
pub(super) fn has_extension(path: &str, ext: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Where a changed file comes in the whole change: migrations, then what impact lists, then the
/// rest of the code, then tests, then docs and lock files.
fn importance(path: &str, impacted: &HashSet<&str>) -> u8 {
    static TEST: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(^|[/.])(tests?|specs?|__tests__|__mocks__|fixtures?)([/.]|$)").ok()
    });
    let lower = path.to_ascii_lowercase();
    if lower.contains("migrat") || has_extension(path, "sql") {
        0
    } else if impacted.contains(path) {
        1
    } else if TEST.as_ref().is_some_and(|t| t.is_match(&lower)) {
        3
    } else if [
        ".md",
        ".mdx",
        ".txt",
        ".po",
        ".lock",
        "lock.json",
        "lock.yaml",
    ]
    .iter()
    .any(|e| lower.ends_with(e))
        || lower.starts_with("docs/")
    {
        4
    } else {
        2
    }
}

/// The whole change: every file it touches by [`importance`] as data, and as text each as `diff`
/// shows it, within one answer, from the `from`th file; past it, the offset to go on from.
pub(super) async fn whole(tools: &Toolset, ask: &Ask<'_>, from: usize) -> Said {
    let engine = ask.engine;
    let patch = engine.patch().await;
    if patch.trim().is_empty() {
        return Said::new(&Diff::default(), no_change(engine.as_ref()));
    }
    let impact = Arc::clone(engine)
        .intel(Question::Impact)
        .await
        .unwrap_or_default();
    let impacted: HashSet<&str> = impact["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["path"].as_str())
        .collect();
    let mut diff = Diff {
        files: nit_code::patch::parse(&patch)
            .iter()
            .map(FileChange::of)
            .collect(),
    };
    diff.files.sort_by_key(|f| importance(&f.path, &impacted));
    let files: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
    let given = tools.patch(engine.as_ref()).await;
    let parts = Parts::new(&patch, &given);
    let mut out = String::new();
    let mut next = from;
    for path in files.iter().skip(from) {
        let text = match file_in(ask, path, &parts).await {
            Ok(said) => capped(&said.text, MOST_DIFF, FILE_REST),
            Err(why) => capped(&why, MOST_DIFF, FILE_REST),
        };
        let part = format!("=== {path}\n{}\n\n", text.trim_end());
        if next > from && out.len() + part.len() > MOST_DIFF {
            break;
        }
        out.push_str(&part);
        next += 1;
    }
    if next < files.len() {
        let _ = writeln!(
            out,
            "({} files left: diff {{\"offset\": {next}}})",
            files.len() - next
        );
    }
    Said::new(&diff, out)
}

/// How to read what a cut file's diff leaves out.
pub(super) const FILE_REST: &str =
    "read the rest of the file with read, \"path:start-end\", from the last line shown";

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::tools::canned::Canned;
    use crate::tools::{defs, plan};
    use nit_code::navigate::{FoundFile, Hits};

    /// `by_syntax` of the one file in `patch`, by nit's token diff `diff` of it.
    fn by_syntax_of(patch: &str, diff: &Value) -> Option<String> {
        let file = nit_code::patch::parse(patch).pop()?;
        by_syntax(patch, &FileChange::read(&file, diff, Vec::new()))
    }

    /// A review of the change `patch`, with nothing for nit's reading to say about it, that
    /// counts how often the patch is asked for.
    struct Plain {
        patch: Arc<String>,
        asked: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl Engine for Plain {
        async fn grep(&self, _: &str, _: bool) -> Result<Hits, String> {
            Ok(Hits::default())
        }
        async fn multi_grep(&self, _: &[String], _: Option<&str>) -> Result<Hits, String> {
            Ok(Hits::default())
        }
        async fn find(&self, _: &str) -> Result<Vec<FoundFile>, String> {
            Ok(Vec::new())
        }
        async fn intel(self: Arc<Self>, question: Question) -> Result<Value, String> {
            Ok(match question {
                Question::Restated { .. } => json!([]),
                _ => Value::Null,
            })
        }
        async fn patch(&self) -> Arc<String> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            Arc::clone(&self.patch)
        }
        async fn github(&self) -> Value {
            Value::Null
        }
        fn scope(&self) -> (String, String) {
            ("feature".into(), "main".into())
        }
        fn root(&self) -> &Path {
            Path::new("/nonexistent")
        }
    }

    /// The whole change is read once, not once for every file it shows.
    #[tokio::test]
    async fn the_whole_change_is_read_once_however_many_files_it_shows() {
        let mut patch = String::new();
        for i in 0..2_000 {
            let _ = write!(
                patch,
                "diff --git a/f{i}.ts b/f{i}.ts\n--- a/f{i}.ts\n+++ b/f{i}.ts\n@@ -1 +1 @@\n-a\n+b\n"
            );
        }
        let plain = Arc::new(Plain {
            patch: Arc::new(patch),
            asked: AtomicUsize::new(0),
        });
        let engine: Arc<dyn Engine> = Arc::clone(&plain) as Arc<dyn Engine>;
        let diff = defs::named("diff").unwrap();
        let said = plan::answer(&Arc::new(Toolset::Standing), &engine, diff, &json!({}))
            .await
            .unwrap();
        let text = &said.text;
        assert!(text.matches("=== f").count() > 100, "{text}");
        // Once for the files' order, once as the patch the run was given.
        assert_eq!(plain.asked.load(Ordering::Relaxed), 2);
        assert!(text.contains(" files left: diff {\"offset\": "), "{text}");
        // The data lists every file, however many the text has room for.
        let files = said.data["files"].as_array().unwrap();
        assert_eq!(files.len(), 2_000);
        assert_eq!(
            files[0],
            json!({"path": "f0.ts", "status": "changed", "added": 1, "removed": 1})
        );
    }

    /// A new migration that restates a 1,600-line function shows the lines that differ from the
    /// definition it replaces and the lines outside it, not the copy again.
    #[test]
    fn a_new_migration_shows_only_what_it_doesnt_restate() {
        let patch = "diff --git a/m.sql b/m.sql\nnew file mode 100644\n--- /dev/null\n+++ b/m.sql\n@@ -0,0 +1,6 @@\n+-- why\n+CREATE OR REPLACE FUNCTION f()\n+  copy;\n+$$;\n+\n+GRANT f;\n";
        let file = nit_code::patch::parse(patch).pop().unwrap();
        let restated: Vec<Restated> = typed(
            &json!([{"name": "f", "line": 2, "end": 4, "earlier": {"path": "a.sql", "line": 1}}]),
        );
        assert_eq!(
            outside(&file, &restated),
            "The rest of the file, outside what it restates:\n+1  -- why\n\n+6  GRANT f;\n"
        );
    }

    /// A change with nothing reformatted and nothing moved: the diff by syntax is the diff itself.
    #[test]
    fn the_diff_by_syntax_is_the_diff_when_there_is_nothing_to_set_aside() {
        let patch = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -3 +3 @@\n-  throw new Response(\"x\");\n+  throw new Response(\"y\");\n";
        let quiet = json!({"noise": [], "moves": [], "additions": {"3": [[22, 1]]}, "deletions": {"3": [[22, 1]]}});
        assert_eq!(by_syntax_of(patch, &quiet).as_deref(), Some(patch));
    }

    #[test]
    fn a_restated_sql_function_is_shown_against_the_one_it_replaces() {
        let restated: Vec<Restated> = typed(&json!([
            {"name": "complete_job", "line": 97, "earlier": {"path": "m/20261117_a.sql", "line": 13},
                "diff": "@@ -40,1 +124,1 @@\n-  SELECT 1;\n+  v := job_wip_balance(p);\n", "cut": 3},
            {"name": "job_wip_balance", "line": 52, "earlier": null, "diff": "", "cut": 0}
        ]));
        assert_eq!(
            restatements(&restated),
            "complete_job (line 97) against the definition it replaces, m/20261117_a.sql:13 (old line numbers -, new +):\n@@ -40,1 +124,1 @@\n-  SELECT 1;\n+  v := job_wip_balance(p);\n…3 more lines of difference: read both.\n\njob_wip_balance (line 52) is new: no earlier definition.\n\n"
        );
    }

    #[test]
    fn an_empty_review_says_so_plainly() {
        assert!(no_change(&Canned)
            .starts_with("This review has no changes: feature has nothing main doesn't"));
    }

    #[test]
    fn the_diff_by_syntax_leaves_moved_lines_out_of_the_real_changes() {
        // Lines 1-2 moved down to 4-5; line 3 is new.
        let patch = "diff --git a/m.ts b/m.ts\n--- a/m.ts\n+++ b/m.ts\n@@ -1,4 +1,5 @@\n-a()\n-b()\n c\n d\n+e()\n+a()\n+b()\n";
        let diff = json!({"noise": [[null, null]], "moves": [{"old": [1, 2], "new": [4, 5]}], "additions": {}, "deletions": {}});
        let said = by_syntax_of(patch, &diff).unwrap();
        assert!(
            said.contains("- lines 1-2 only moved, unchanged, to 4-5"),
            "{said}"
        );
        assert!(said.ends_with(":\n    3+ e()\n"), "{said}");
        assert!(!said.contains("a()"), "{said}");
        assert_eq!(by_syntax_of("", &Value::Null), None);
    }

    /// A change that only adds lines has nothing to compare by token: every line is real, not
    /// "unchanged".
    #[test]
    fn a_change_that_only_adds_lines_is_all_real() {
        let patch = "diff --git a/s.ts b/s.ts\n--- a/s.ts\n+++ b/s.ts\n@@ -1,2 +1,4 @@\n a()\n+b()\n+c()\n d()\n";
        let empty = json!({"noise": [], "moves": [], "additions": {}, "deletions": {}});
        let said = by_syntax_of(patch, &empty).unwrap();
        assert!(!said.contains("isn't changed"), "{said}");
        // Every line is real and none moved: the diff itself says it.
        assert_eq!(said, patch);
    }
}
