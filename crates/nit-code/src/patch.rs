//! The review's patch read the way the page reads it (`parsePatchFiles` in `@pierre/diffs`), so
//! hunk and change indexes here are the page's: the page asks for noise by those indexes.

use std::collections::HashSet;

use ahash::AHashMap as HashMap;
use std::sync::{Arc, LazyLock};

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Change,
    New,
    Deleted,
    RenamePure,
    RenameChanged,
}

#[derive(Debug, Clone)]
pub struct FileDiff {
    pub name: String,
    /// Set for renames only.
    pub prev_name: Option<String>,
    pub kind: Kind,
    pub hunks: Vec<Hunk>,
    /// The lines the hunks show of each side, in order, without line ends.
    pub addition_lines: Lines,
    pub deletion_lines: Lines,
}

/// One side's lines of a file's hunks, kept as places in the patch they were read from: a 50 MB
/// patch is two million lines, and a copy of each was ten times the patch.
#[derive(Debug, Clone, Default)]
pub struct Lines {
    text: Option<Arc<String>>,
    /// Where the file's part starts in `text`: the spans count from it.
    base: usize,
    spans: Vec<(u32, u32)>,
}

impl Lines {
    #[must_use]
    pub fn get(&self, i: usize) -> Option<&str> {
        let (start, end) = *self.spans.get(i)?;
        let text = self.text.as_deref()?;
        text.get(self.base + start as usize..self.base + end as usize)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.range(0, self.spans.len())
    }

    /// The `n` lines from `from` on, found by index: a line past the end reads as empty.
    pub fn range(&self, from: usize, n: usize) -> impl Iterator<Item = &str> {
        (from..from + n).map(|i| self.get(i).unwrap_or_default())
    }

    fn in_part(text: &Arc<String>, base: usize) -> Self {
        Self {
            text: Some(Arc::clone(text)),
            base,
            spans: Vec::new(),
        }
    }

    /// Adds the line at `start..end` of the part.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a file's part is under 4 GB"
    )]
    fn push(&mut self, start: usize, end: usize) {
        self.spans.push((start as u32, end as u32));
    }
}

#[derive(Debug, Clone)]
pub struct Hunk {
    pub deletion_start: u32,
    pub addition_start: u32,
    pub parts: Vec<Part>,
}

impl Hunk {
    /// How many lines it shows of the new side.
    #[must_use]
    pub fn new_lines(&self) -> u32 {
        self.parts
            .iter()
            .map(|p| match *p {
                Part::Context(n) => n,
                Part::Change(c) => c.additions,
            })
            .sum()
    }
}

/// One change of a file's diff, with where it sits on each side. Lines are 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changed {
    pub hunk: usize,
    /// Its place among its hunk's changes: the page's index for it.
    pub index: usize,
    pub old_line: u32,
    pub new_line: u32,
    pub change: Change,
}

impl FileDiff {
    /// Every change, in order.
    pub fn changes(&self) -> impl Iterator<Item = Changed> + '_ {
        (0..self.hunks.len()).flat_map(|h| self.changes_in(h))
    }

    /// The changes of hunk `h`, in order.
    pub fn changes_in(&self, h: usize) -> impl Iterator<Item = Changed> + '_ {
        let hunk = self.hunks.get(h);
        let mut at = hunk.map_or((0, 0), |k| (k.deletion_start, k.addition_start));
        let mut index = 0;
        hunk.into_iter()
            .flat_map(|k| &k.parts)
            .filter_map(move |part| match *part {
                Part::Context(n) => {
                    at = (at.0 + n, at.1 + n);
                    None
                }
                Part::Change(change) => {
                    let found = Changed {
                        hunk: h,
                        index,
                        old_line: at.0,
                        new_line: at.1,
                        change,
                    };
                    at = (at.0 + change.deletions, at.1 + change.additions);
                    index += 1;
                    Some(found)
                }
            })
    }

    /// The lines a change took out.
    pub fn removed(&self, c: &Changed) -> impl Iterator<Item = &str> {
        let Change {
            deletion_index,
            deletions,
            ..
        } = c.change;
        self.deletion_lines
            .range(deletion_index, deletions as usize)
    }

    /// The lines a change put in.
    pub fn added(&self, c: &Changed) -> impl Iterator<Item = &str> {
        let Change {
            addition_index,
            additions,
            ..
        } = c.change;
        self.addition_lines
            .range(addition_index, additions as usize)
    }

    /// The lines it adds or changes on the new side.
    #[must_use]
    pub fn added_runs(&self) -> Runs {
        let mut runs = Runs::default();
        for c in self.changes().filter(|c| c.change.additions > 0) {
            runs.push(c.new_line, c.new_line + c.change.additions - 1);
        }
        runs
    }
}

/// Line numbers kept as sorted runs, `(first, last)`, joined where they touch: an added file of
/// 100,000 lines is one run, asked about by binary search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runs(Vec<(u32, u32)>);

impl Runs {
    /// Adds `first..=last`, which starts no earlier than the runs before it.
    fn push(&mut self, first: u32, last: u32) {
        match self.0.last_mut() {
            Some((_, end)) if first <= end.saturating_add(1) => *end = (*end).max(last),
            _ => self.0.push((first, last)),
        }
    }

    /// The run that ends at or after `line`.
    fn from(&self, line: u32) -> Option<(u32, u32)> {
        let at = self.0.partition_point(|&(_, last)| last < line);
        self.0.get(at).copied()
    }

    #[must_use]
    pub fn contains(&self, line: u32) -> bool {
        self.from(line).is_some_and(|(first, _)| first <= line)
    }

    /// Whether every line of `first..=last` is in.
    #[must_use]
    pub fn covers(&self, first: u32, last: u32) -> bool {
        self.from(first)
            .is_some_and(|(a, b)| a <= first && last <= b)
    }

    /// Whether any line of `first..=last` is in.
    #[must_use]
    pub fn overlaps(&self, first: u32, last: u32) -> bool {
        first <= last && self.from(first).is_some_and(|(a, _)| a <= last)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Context(u32),
    Change(Change),
}

/// Removed lines replaced by added lines; the indexes are into the file's line lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub deletions: u32,
    pub additions: u32,
    pub deletion_index: usize,
    pub addition_index: usize,
}

/// `text` split before every line that starts with `prefix` (never an empty first part).
#[must_use]
pub fn split_before<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, _) in text.match_indices(&format!("\n{prefix}")) {
        parts.push(&text[start..=i]);
        start = i + 1;
    }
    parts.push(&text[start..]);
    parts
}

/// The files of a git patch. Plain unified diffs (no `diff --git`) read as none: nit's patch is
/// always git's.
#[must_use]
pub fn parse(patch: &str) -> Vec<FileDiff> {
    parse_shared(&Arc::new(patch.to_owned()))
}

/// [`parse`], the files' lines kept as places in `patch` rather than copies of them.
#[must_use]
pub fn parse_shared(patch: &Arc<String>) -> Vec<FileDiff> {
    if !(patch.starts_with("diff --git") || patch.contains("\ndiff --git")) {
        return Vec::new();
    }
    file_parts(patch)
        .filter_map(|part| file(patch, part))
        .collect()
}

/// Each file's part of a git patch, in order.
fn file_parts(patch: &str) -> impl Iterator<Item = &str> {
    split_before(patch, "diff --git")
        .into_iter()
        .filter(|part| part.starts_with("diff --git"))
}

/// Where `inner`, a slice of `outer`, starts in it.
fn offset_in(outer: &str, inner: &str) -> usize {
    inner.as_ptr() as usize - outer.as_ptr() as usize
}

/// Line numbers changed on each side: added lines (new side) and removed lines (old side).
#[must_use]
pub fn changed_lines(file: &FileDiff) -> (Vec<u32>, Vec<u32>) {
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    for c in file.changes() {
        removed.extend(c.old_line..c.old_line + c.change.deletions);
        added.extend(c.new_line..c.new_line + c.change.additions);
    }
    (added, removed)
}

/// The lines a patch adds: `(path, line, text)`, line 1-based on the new side.
#[must_use]
pub fn additions(patch: &str) -> Vec<(String, u64, String)> {
    let mut out = Vec::new();
    for file in parse(patch) {
        for c in file.changes() {
            for (i, text) in file.added(&c).enumerate() {
                out.push((
                    file.name.clone(),
                    u64::from(c.new_line) + i as u64,
                    text.to_owned(),
                ));
            }
        }
    }
    out
}

/// The files a patch changes, in order: new side (a deleted file's old path).
#[must_use]
pub fn changed_paths(patch: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    file_parts(patch)
        .filter_map(header)
        .map(|(_, new)| new)
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// Line ranges a file's hunks cover, per side, inclusive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hunks {
    /// The file's path on the old side (`a/`): another one when it was renamed.
    pub old_path: String,
    pub old: Vec<(i64, i64)>,
    pub new: Vec<(i64, i64)>,
}

/// Line ranges each file's hunks cover, per side, from a git patch, in the patch's order.
#[must_use]
pub fn hunk_ranges(patch: &str) -> Vec<(String, Hunks)> {
    let mut files: Vec<(String, Hunks)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for part in file_parts(patch) {
        let Some((old, new)) = header(part) else {
            continue;
        };
        // A file seen twice keeps its first place and starts over, as a Map's set does.
        let i = *at.entry(new.clone()).or_insert_with(|| {
            files.push((new, Hunks::default()));
            files.len() - 1
        });
        let mut hunks = Hunks {
            old_path: old,
            ..Hunks::default()
        };
        for h in part.split('\n').filter_map(hunk_header) {
            let (os, oc) = (i64::from(h.deletion_start), i64::from(h.deletion_count));
            let (ns, nc) = (i64::from(h.addition_start), i64::from(h.addition_count));
            if oc != 0 {
                hunks.old.push((os, os + oc - 1));
            }
            if nc != 0 {
                hunks.new.push((ns, ns + nc - 1));
            }
        }
        files[i].1 = hunks;
    }
    files
}

/// A patch cut into its files' parts once, for asking about many files: looking each up in the
/// whole patch reads all of it again for every file.
pub struct FileDiffs<'a> {
    /// Each part by its file's path; the first part to name a path keeps it.
    parts: HashMap<String, &'a str>,
}

impl<'a> FileDiffs<'a> {
    #[must_use]
    pub fn new(patch: &'a str) -> Self {
        let mut parts = HashMap::new();
        for part in file_parts(patch) {
            if let Some((_, path)) = header(part) {
                parts.entry(path).or_insert(part);
            }
        }
        Self { parts }
    }

    /// One file's part of the patch, or empty.
    #[must_use]
    pub fn of(&self, path: &str) -> &'a str {
        self.parts.get(path).copied().unwrap_or_default()
    }
}

/// One file's part of a patch, or empty.
#[must_use]
#[allow(
    clippy::similar_names,
    reason = "`patch` and `path`, as the callers name them"
)]
pub fn file_diff(patch: &str, path: &str) -> String {
    FileDiffs::new(patch).of(path).to_owned()
}

/// Where `anchor`'s lines are now in `lines`, nearest to `near` (1-based), or `None` when the file
/// no longer has those lines. Trailing whitespace doesn't count.
#[must_use]
pub fn locate_lines(lines: &[&str], anchor: &[String], near: u32) -> Option<u32> {
    if anchor.is_empty() || anchor.len() > lines.len() {
        return None;
    }
    let near = i64::from(near);
    let mut best: Option<i64> = None;
    for i in 0..=lines.len() - anchor.len() {
        let same = anchor
            .iter()
            .zip(&lines[i..])
            .all(|(a, l)| l.trim_end() == a.trim_end());
        let at = i64::try_from(i).unwrap_or(i64::MAX) + 1;
        if same && best.is_none_or(|b| (at - near).abs() < (b - near).abs()) {
            best = Some(at);
        }
    }
    best.and_then(|b| u32::try_from(b).ok())
}

static GIT_HEADER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"^diff --git ("a/(?:[^"\\]|\\.)*"|a/.+?) ("b/(?:[^"\\]|\\.)*"|b/.+?)$"#).ok()
});
static FILENAME_HEADER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(---|\+\+\+)\s+([^\t\r\n]+)").ok());

fn file(patch: &Arc<String>, part: &str) -> Option<FileDiff> {
    let base = offset_in(patch, part);
    let mut file: Option<FileDiff> = None;
    // A patch has only the hunks' lines, so indexes run on across hunks.
    let (mut deletion_index, mut addition_index) = (0, 0);
    for chunk in split_before(part, "@@ ") {
        let mut lines: Vec<&str> = chunk.split_inclusive('\n').collect();
        let header = lines.first().and_then(|l| hunk_header(l));
        let Some(h) = header.filter(|_| file.is_some()) else {
            if file.is_none() {
                let mut f = header_of(part);
                f.addition_lines = Lines::in_part(patch, base);
                f.deletion_lines = Lines::in_part(patch, base);
                file = Some(f);
            }
            continue;
        };
        let Some(f) = file.as_mut() else { continue };
        while lines
            .last()
            .is_some_and(|l| l.trim_end_matches(['\r', '\n']).is_empty())
        {
            lines.pop();
        }
        let mut hunk = Hunk {
            deletion_start: h.deletion_start,
            addition_start: h.addition_start,
            parts: Vec::new(),
        };
        let (mut added, mut deleted) = (0, 0);
        for raw in lines.iter().skip(1) {
            let body = raw.starts_with(['+', '-', ' ']);
            if added >= h.addition_count
                && deleted >= h.deletion_count
                && !raw.starts_with('\\')
                && (!body || format_separator(raw))
            {
                break;
            }
            let start = offset_in(part, raw) + 1;
            let end = start + raw[1..].trim_end_matches('\n').len();
            match raw.as_bytes().first() {
                Some(b'+') => {
                    change(&mut hunk.parts, deletion_index, addition_index, |c| {
                        c.additions += 1;
                    });
                    f.addition_lines.push(start, end);
                    addition_index += 1;
                    added += 1;
                }
                Some(b'-') => {
                    change(&mut hunk.parts, deletion_index, addition_index, |c| {
                        c.deletions += 1;
                    });
                    f.deletion_lines.push(start, end);
                    deletion_index += 1;
                    deleted += 1;
                }
                Some(b' ') => {
                    if let Some(Part::Context(n)) = hunk.parts.last_mut() {
                        *n += 1;
                    } else {
                        hunk.parts.push(Part::Context(1));
                    }
                    f.addition_lines.push(start, end);
                    f.deletion_lines.push(start, end);
                    addition_index += 1;
                    deletion_index += 1;
                    added += 1;
                    deleted += 1;
                }
                _ => {}
            }
        }
        // A hunk whose header miscounts its lines is placed by what it holds, as the page does.
        if added != h.addition_count || deleted != h.deletion_count {
            hunk.addition_start = h
                .addition_start
                .saturating_sub(u32::from(h.addition_count != 0))
                + u32::from(added != 0);
            hunk.deletion_start = h
                .deletion_start
                .saturating_sub(u32::from(h.deletion_count != 0))
                + u32::from(deleted != 0);
        }
        f.hunks.push(hunk);
    }
    let mut file = file?;
    realign(&mut file);
    Some(file)
}

/// Counts a line into the change block it continues, or one it starts.
fn change(
    parts: &mut Vec<Part>,
    deletion_index: usize,
    addition_index: usize,
    count: impl FnOnce(&mut Change),
) {
    if !matches!(parts.last(), Some(Part::Change(_))) {
        parts.push(Part::Change(Change {
            deletions: 0,
            additions: 0,
            deletion_index,
            addition_index,
        }));
    }
    if let Some(Part::Change(c)) = parts.last_mut() {
        count(c);
    }
}

fn format_separator(line: &str) -> bool {
    line.strip_prefix("--")
        .is_some_and(|rest| rest.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r')))
}

/// The old and new paths a file's part of a git patch names, git's quoting undone; `None` when
/// it names none.
pub(crate) fn header(part: &str) -> Option<(String, String)> {
    let h = read_header(part);
    (!h.new.is_empty()).then_some((h.old, h.new))
}

/// What the lines of a file's part before its first hunk say of it.
struct Header {
    old: String,
    new: String,
    kind: Kind,
}

fn read_header(part: &str) -> Header {
    let mut h = Header {
        old: String::new(),
        new: String::new(),
        kind: Kind::Change,
    };
    for line in part.lines().take_while(|l| !l.starts_with("@@ ")) {
        if line.starts_with("diff --git") {
            if let Some((old, new)) = git_names(line) {
                (h.old, h.new) = (old, new);
            }
            continue;
        }
        let named = if line.starts_with("---") || line.starts_with("+++") {
            FILENAME_HEADER.as_ref().and_then(|re| re.captures(line))
        } else {
            None
        };
        if let Some(m) = named {
            let name = decode_name(&m[2], true);
            if name != "/dev/null" {
                if &m[1] == "---" {
                    h.old.clone_from(&name);
                }
                h.new = name;
            }
        } else if line.starts_with("new file mode") {
            h.kind = Kind::New;
        } else if line.starts_with("deleted file mode") {
            h.kind = Kind::Deleted;
        } else if line.starts_with("similarity index") {
            h.kind = if line.starts_with("similarity index 100%") {
                Kind::RenamePure
            } else {
                Kind::RenameChanged
            };
        } else if let Some(rest) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            h.old = decode_name(rest, false);
        } else if let Some(rest) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            h.new = decode_name(rest, false);
        }
    }
    h
}

/// The two paths of a `diff --git` line. Git quotes a path holding a tab, a quote or a
/// backslash; an unquoted one may hold " b/", and is split, as git splits it, where both sides
/// name one path.
fn git_names(line: &str) -> Option<(String, String)> {
    let names = line.trim().strip_prefix("diff --git ")?;
    if let Some(plain) = names.strip_prefix("a/").filter(|n| !n.ends_with('"')) {
        let splits = plain
            .match_indices(" b/")
            .filter(|(at, _)| *at > 0)
            .map(|(at, _)| (&plain[..at], &plain[at + 3..]));
        let (old, new) = splits
            .clone()
            .find(|(old, new)| old == new)
            .or_else(|| splits.clone().next())?;
        return Some((old.to_owned(), new.to_owned()));
    }
    let m = GIT_HEADER.as_ref()?.captures(line.trim())?;
    Some((decode_name(&m[1], true), decode_name(&m[2], true)))
}

fn header_of(part: &str) -> FileDiff {
    let h = read_header(part);
    let renamed = matches!(h.kind, Kind::RenamePure | Kind::RenameChanged);
    FileDiff {
        prev_name: renamed.then_some(h.old),
        name: h.new,
        kind: h.kind,
        hunks: Vec::new(),
        addition_lines: Lines::default(),
        deletion_lines: Lines::default(),
    }
}

struct HunkHeader {
    deletion_start: u32,
    deletion_count: u32,
    addition_start: u32,
    addition_count: u32,
}

/// `@@ -a,b +c,d @@`, the counts defaulting to 1.
fn hunk_header(line: &str) -> Option<HunkHeader> {
    fn number(s: &str) -> Option<(u32, &str)> {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        Some((s[..end].parse().ok()?, &s[end..]))
    }
    fn side(s: &str) -> Option<(u32, u32, &str)> {
        let (start, rest) = number(s)?;
        match rest.strip_prefix(',') {
            Some(rest) => number(rest).map(|(count, rest)| (start, count, rest)),
            None => Some((start, 1, rest)),
        }
    }
    let (deletion_start, deletion_count, rest) = side(line.strip_prefix("@@ -")?)?;
    let (addition_start, addition_count, rest) = side(rest.strip_prefix(" +")?)?;
    rest.starts_with(" @@").then_some(HunkHeader {
        deletion_start,
        deletion_count,
        addition_start,
        addition_count,
    })
}

/// A name from a diff header: git quotes names with unusual characters, C style.
fn decode_name(raw: &str, strip_prefix: bool) -> String {
    let raw = raw.trim();
    let name = unquote(raw).unwrap_or_else(|| raw.to_owned());
    match name.strip_prefix("a/").or_else(|| name.strip_prefix("b/")) {
        Some(rest) if strip_prefix => rest.to_owned(),
        _ => name,
    }
}

fn unquote(input: &str) -> Option<String> {
    let mut chars = input.strip_prefix('"')?.chars().peekable();
    let mut out = String::new();
    let mut bytes = Vec::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push_str(&String::from_utf8_lossy(&std::mem::take(&mut bytes)));
            if c == '"' {
                return Some(out);
            }
            out.push(c);
            continue;
        }
        let named = match chars.peek()? {
            '"' => Some('"'),
            '\\' => Some('\\'),
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            't' => Some('\t'),
            'n' => Some('\n'),
            'v' => Some('\x0b'),
            'f' => Some('\x0c'),
            'r' => Some('\r'),
            _ => None,
        };
        if let Some(n) = named {
            chars.next();
            out.push_str(&String::from_utf8_lossy(&std::mem::take(&mut bytes)));
            out.push(n);
            continue;
        }
        // Octal bytes, decoded together as UTF-8.
        let digits: String = (0..3).filter_map(|_| chars.next()).collect();
        if digits.len() != 3 || !digits.starts_with(['0', '1', '2', '3']) {
            return None;
        }
        bytes.push(u8::from_str_radix(&digits, 8).ok()?);
    }
    None
}

/// Change blocks with more lines on one side are re-split so the paired lines are the most
/// alike, never across context: the page's `realignChangeContentBySimilarity`.
fn realign(file: &mut FileDiff) {
    for h in 0..file.hunks.len() {
        let mut i = 0;
        while i < file.hunks[h].parts.len() {
            if let Part::Change(c) = file.hunks[h].parts[i] {
                if let Some(blocks) = realign_block(file, c) {
                    let n = blocks.len();
                    file.hunks[h]
                        .parts
                        .splice(i..=i, blocks.into_iter().map(Part::Change));
                    i += n.saturating_sub(1);
                }
            }
            i += 1;
        }
    }
}

fn realign_block(file: &FileDiff, c: Change) -> Option<Vec<Change>> {
    let (dels, adds) = (c.deletions as usize, c.additions as usize);
    let pairs = dels.min(adds);
    let surplus = dels.abs_diff(adds);
    if pairs == 0 || surplus == 0 || pairs * (surplus + 1) > 4096 {
        return None;
    }
    let stripped = |lines: &Lines, from: usize, n: usize| -> Vec<Vec<u16>> {
        (from..from + n)
            .map(|i| {
                lines
                    .get(i)
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
                    .encode_utf16()
                    .collect()
            })
            .collect()
    };
    let d = stripped(&file.deletion_lines, c.deletion_index, dels);
    let a = stripped(&file.addition_lines, c.addition_index, adds);
    let longer = adds > dels;
    let (mut best, mut best_score) = (0, -1.0);
    for offset in 0..=surplus {
        let score: f64 = (0..pairs)
            .map(|p| {
                similarity(
                    &d[p + if longer { 0 } else { offset }],
                    &a[p + if longer { offset } else { 0 }],
                )
            })
            .sum();
        if offset == 0 {
            #[allow(clippy::cast_precision_loss, reason = "at most 4096 pairs")]
            let bonus = pairs as f64 * 0.5;
            best_score = score + bonus;
        } else if score > best_score {
            best_score = score;
            best = offset;
        }
    }
    if best == 0 {
        return None;
    }
    let block =
        |deletions: usize, additions: usize, deletion_index: usize, addition_index: usize| {
            #[allow(clippy::cast_possible_truncation, reason = "counts came from u32")]
            let (deletions, additions) = (deletions as u32, additions as u32);
            (deletions > 0 || additions > 0).then_some(Change {
                deletions,
                additions,
                deletion_index,
                addition_index,
            })
        };
    let (di, ai) = (c.deletion_index, c.addition_index);
    let blocks = if longer {
        [
            block(0, best, di, ai),
            block(pairs, pairs, di, ai + best),
            block(0, adds - pairs - best, di + pairs, ai + best + pairs),
        ]
    } else {
        [
            block(best, 0, di, ai),
            block(pairs, pairs, di + best, ai),
            block(dels - pairs - best, 0, di + best + pairs, ai + pairs),
        ]
    };
    Some(blocks.into_iter().flatten().collect())
}

#[allow(clippy::cast_precision_loss, reason = "line lengths")]
fn similarity(a: &[u16], b: &[u16]) -> f64 {
    if a == b {
        return 1.0;
    }
    let (max, min) = (a.len().max(b.len()), a.len().min(b.len()));
    if min == 0 {
        return 0.0;
    }
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(min - prefix)
        .take_while(|(x, y)| x == y)
        .count();
    (prefix + suffix) as f64 / max as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[test]
    fn names_kinds_and_changes() {
        let patch = "diff --git \"a/caf\\303\\251.ts\" \"b/caf\\303\\251.ts\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/caf\\303\\251.ts\"\n@@ -0,0 +1,2 @@\n+a\n+b\n\
diff --git a/old.ts b/new.ts\nsimilarity index 90%\nrename from old.ts\nrename to new.ts\n--- a/old.ts\n+++ b/new.ts\n@@ -1,3 +1,3 @@\n x\n-y\n+z\n w\n";
        let files = parse(patch);
        assert_eq!(files.len(), 2);
        assert_eq!(
            (
                files[0].name.as_str(),
                files[0].kind,
                files[0].prev_name.as_deref()
            ),
            ("café.ts", Kind::New, None)
        );
        assert_eq!(changed_lines(&files[0]), (vec![1, 2], vec![]));
        assert_eq!(
            (files[1].name.as_str(), files[1].prev_name.as_deref()),
            ("new.ts", Some("old.ts"))
        );
        assert_eq!(files[1].hunks[0].parts.len(), 3);
        assert_eq!(changed_lines(&files[1]), (vec![2], vec![2]));
    }

    const PAY: &str = "diff --git a/src/pay.ts b/src/pay.ts
--- a/src/pay.ts
+++ b/src/pay.ts
@@ -3,3 +3,3 @@ export function pay(amount: number) {
 export function pay(amount: number) {
-  return amount;
+  return amount * 100;
 }
";

    #[test]
    fn hunk_ranges_per_side() {
        assert_eq!(
            hunk_ranges(PAY),
            [(
                "src/pay.ts".to_string(),
                Hunks {
                    old_path: "src/pay.ts".to_string(),
                    old: vec![(3, 5)],
                    new: vec![(3, 5)]
                }
            )]
        );
    }

    #[test]
    fn file_diff_finds_one_files_part() {
        let two = format!("{PAY}diff --git a/b.ts b/b.ts\n+x\n");
        assert_eq!(file_diff(&two, "src/pay.ts"), PAY);
        assert_eq!(file_diff(&two, "b.ts"), "diff --git a/b.ts b/b.ts\n+x\n");
        assert_eq!(file_diff(&two, "pay.ts"), "");
    }

    #[test]
    fn a_conversations_lines_are_found_where_they_moved() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        let file = ["a", "x", "y", "b", "x", "y", "c"];
        assert_eq!(locate_lines(&file, &s(&["x", "y"]), 2), Some(2)); // unchanged
        assert_eq!(locate_lines(&file, &s(&["x", "y"]), 6), Some(5)); // nearest of two copies
        let moved = [&["new"][..], &file[..]].concat();
        assert_eq!(locate_lines(&moved, &s(&["b"]), 4), Some(5)); // moved down a line
        assert_eq!(locate_lines(&file, &s(&["x  "]), 2), Some(2)); // trailing whitespace doesn't count
        assert_eq!(locate_lines(&file, &s(&["gone"]), 2), None);
    }

    #[test]
    fn changed_paths_are_each_file_once_in_order() {
        assert_eq!(
            changed_paths("diff --git a/x b/y\ndiff --git a/x b/y\ndiff --git a/z b/z\n"),
            ["y", "z"]
        );
    }

    /// Git quotes a path holding a tab, a quote or a backslash, whatever `core.quotePath` says:
    /// every reader of the patch finds the file by the path it reads as.
    #[test]
    fn a_quoted_path_is_read_as_the_path_it_names() {
        let plain = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-a\n+b\n";
        let tab = "diff --git \"a/x\\ty.ts\" \"b/x\\ty.ts\"\n--- \"a/x\\ty.ts\"\n+++ \"b/x\\ty.ts\"\n@@ -5,2 +5,2 @@\n-c\n+d\n k\n";
        let quote = "diff --git \"a/say \\\"hi\\\".ts\" \"b/say \\\"hi\\\".ts\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/say \\\"hi\\\".ts\"\n@@ -0,0 +1 @@\n+e\n";
        let patch = format!("{plain}{tab}{quote}");
        let (tab_path, quote_path) = ("x\ty.ts", "say \"hi\".ts");
        assert_eq!(changed_paths(&patch), ["a.ts", tab_path, quote_path]);
        let ranges = hunk_ranges(&patch);
        assert_eq!(ranges[0].1.new, [(1, 1)]);
        assert_eq!(
            ranges[1],
            (
                tab_path.to_owned(),
                Hunks {
                    old_path: tab_path.to_owned(),
                    old: vec![(5, 6)],
                    new: vec![(5, 6)]
                }
            )
        );
        assert_eq!(
            (ranges[2].0.as_str(), &ranges[2].1.new),
            (quote_path, &vec![(1, 1)])
        );
        let parts = FileDiffs::new(&patch);
        assert_eq!((parts.of(tab_path), parts.of(quote_path)), (tab, quote));
        let names: Vec<String> = parse(&patch).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["a.ts", tab_path, quote_path]);
    }

    /// An unquoted path may hold " b/": git's split is where both sides name one path.
    #[test]
    fn a_path_holding_b_slash_is_split_where_both_sides_agree() {
        let patch = "diff --git a/x b/y.ts b/x b/y.ts\nold mode 100644\nnew mode 100755\n";
        assert_eq!(changed_paths(patch), ["x b/y.ts"]);
        assert_eq!(FileDiffs::new(patch).of("x b/y.ts"), patch);
    }

    /// An added line that starts with `++ ` is code, not a file's header.
    #[test]
    fn additions_are_the_added_lines_with_their_new_numbers() {
        let patch = "diff --git a/p.ts b/p.ts\n--- a/p.ts\n+++ b/p.ts\n@@ -20,2 +20,4 @@\n x\n+const c = 1;\n+++ i;\n y\n";
        assert_eq!(
            additions(patch),
            [
                ("p.ts".to_owned(), 21, "const c = 1;".to_owned()),
                ("p.ts".to_owned(), 22, "++ i;".to_owned())
            ]
        );
    }

    /// A change of 20,000 files is read in one pass: each file found by its path, not by a
    /// scan of the files before it.
    #[test]
    fn hunk_ranges_of_a_very_large_change_stay_linear() {
        let patch = (0..20_000).fold(String::new(), |mut patch, i| {
            let _ = write!(
                patch,
                "diff --git a/f{i}.ts b/f{i}.ts\n--- a/f{i}.ts\n+++ b/f{i}.ts\n@@ -1 +1 @@\n-a\n+b\n"
            );
            patch
        });
        let files = hunk_ranges(&patch);
        assert_eq!(files.len(), 20_000);
        assert_eq!(files[19_999].1.new, [(1, 1)]);
    }

    #[test]
    fn uneven_changes_pair_the_most_alike_lines() {
        // One line became three: the old line pairs with the new line most like it, the last.
        let patch = "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1,3 @@\n-const total = sum(a, b);\n+// a\n+// b\n+const total = sum(a, b, c);\n";
        let parts = &parse(patch)[0].hunks[0].parts;
        assert_eq!(
            parts,
            &[
                Part::Change(Change {
                    deletions: 0,
                    additions: 2,
                    deletion_index: 0,
                    addition_index: 0
                }),
                Part::Change(Change {
                    deletions: 1,
                    additions: 1,
                    deletion_index: 0,
                    addition_index: 2
                }),
            ]
        );
    }
}
