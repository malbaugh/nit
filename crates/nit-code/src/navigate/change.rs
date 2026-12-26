//! What kind of change a changed declaration had, and what of it other code can observe.
//!
//! Callers are the reach of a changed signature, and of a changed return when they use what it
//! returns. A changed thrown value is read by whoever catches it up the call chain, checks its
//! status or matches its message; a changed string by whoever matches the old one, in code,
//! tests and the specs that declare it. A change that touches none of these stays inside the
//! body. nit reads the changed lines by text, as a reviewer would: `throw`, `return`, the
//! strings, statuses and classes on them.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use serde::Serialize;

use crate::patch::FileDiff;
use nit_core::Symbol;

/// A file's changed lines: added ones by their new line number, removed ones by their old.
#[derive(Default)]
pub(super) struct Lines {
    pub added: Vec<(u32, String)>,
    pub removed: Vec<(u32, String)>,
}

pub(super) fn lines(file: &FileDiff) -> Lines {
    let mut out = Lines::default();
    let numbered = |first: u32, lines: &mut dyn Iterator<Item = &str>| -> Vec<(u32, String)> {
        (first..)
            .zip(lines)
            .map(|(l, t)| (l, t.to_owned()))
            .collect()
    };
    for c in file.changes() {
        out.removed
            .extend(numbered(c.old_line, &mut file.removed(&c)));
        out.added.extend(numbered(c.new_line, &mut file.added(&c)));
    }
    out
}

/// Something a changed value carries that other code can depend on, and how to find who does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Observable {
    /// An HTTP status: read where a line checks a status, or a spec declares it.
    Status(String),
    /// A class thrown: caught by `instanceof` or a typed `catch`.
    Class(String),
    /// A content type: declared in specs and checked in code.
    ContentType(String),
    /// A message or other text: matched wherever it is written. Last, so a cap leaves the
    /// values fewer lines carry.
    Text(String),
}

impl Observable {
    /// How the answer names it.
    pub(super) fn label(&self) -> String {
        match self {
            Self::Status(n) => format!("status {n}"),
            Self::Text(t) => format!("\"{t}\""),
            Self::Class(c) => format!("a thrown {c}"),
            Self::ContentType(t) => t.clone(),
        }
    }

    /// The text to search for.
    pub(super) fn needle(&self) -> &str {
        match self {
            Self::Status(t) | Self::Text(t) | Self::Class(t) | Self::ContentType(t) => t,
        }
    }

    /// Whether a line holding the needle reads this value: a status where the line speaks of a
    /// status or declares one (a spec's `"429":`), a class where it is caught or tested.
    pub(super) fn read_on(&self, line: &str, contract: bool) -> bool {
        // A line that throws or builds the same value makes it; it doesn't read it.
        if !contract && matches(&THROWS, line) {
            return false;
        }
        let lower = line.to_ascii_lowercase();
        match self {
            // A status written as a key (`"429": {`) or a case declares or reads it in any
            // file: specs live in code too.
            Self::Status(n) => {
                lower.contains("status")
                    || [format!("\"{n}\":"), format!("'{n}':"), format!("case {n}")]
                        .iter()
                        .any(|d| line.contains(d.as_str()))
                    || (contract
                        && [format!("\"{n}\""), format!("'{n}'"), format!("{n}:")]
                            .iter()
                            .any(|d| line.contains(d.as_str())))
            }
            Self::Class(_) => ["instanceof", "catch", "is_a", "isinstance", "except"]
                .iter()
                .any(|w| lower.contains(w)),
            Self::Text(_) | Self::ContentType(_) => true,
        }
    }
}

impl Observable {
    /// Whether a line that reads this value declares it: a spec, or a status written as a key
    /// in code. These come first: a spec that still says the old value is the finding.
    pub(super) fn declared_on(&self, line: &str, contract: bool) -> bool {
        contract
            || matches!(self, Self::Status(n) if [format!("\"{n}\":"), format!("'{n}':")]
                .iter()
                .any(|d| line.contains(d.as_str())))
    }
}

/// The most values of one declaration whose readers are looked for.
pub(super) const MOST_OBSERVABLES: usize = 8;

/// What part of a declaration a change reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub(super) enum ChangeKind {
    Signature,
    Throws,
    Returns,
    Literal,
    /// None of the others: the change stays inside the body.
    Body,
}

impl ChangeKind {
    /// Whether its callers' code can break by it alone.
    pub(super) const fn reaches_callers(self) -> bool {
        matches!(self, Self::Signature | Self::Returns)
    }

    /// Whether it changes a value other code reads: a thrown or returned one, or a string.
    pub(super) const fn is_read(self) -> bool {
        matches!(self, Self::Throws | Self::Returns | Self::Literal)
    }
}

/// What a changed declaration had changed, and what the changed thrown or returned values and
/// strings carry.
#[derive(Default)]
pub(super) struct Reading {
    pub kinds: Vec<ChangeKind>,
    pub observables: Vec<Observable>,
}

static THROWS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\b(throw|raise|reject)\b|\bErr\(|panic!|\bnew\s+\w*(Error|Exception|Response)\b")
        .ok()
});
static RETURNS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\b(return|yield)\b|\.(json|send|status|end)\(|\bResponse\.json\(").ok()
});
static STATUS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)status\W{0,4}([1-5]\d\d)\b|\.status\(([1-5]\d\d)\)").ok());
static STRING: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#""([^"\\\n]{3,160})"|'([^'\\\n]{3,160})'"#).ok());
static CLASS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\bnew\s+([A-Z]\w*)\s*\(").ok());
static CONTENT_TYPE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(application|text|image|multipart)/[a-z0-9.+-]+").ok());

/// A changed line that builds a class to throw or return makes the declaration's value differ
/// from the classes it builds elsewhere (a 404 now a `NotFoundError`, the rest still an
/// `ApiError`):
/// what checks for those classes is what can break.
fn sibling_classes(
    observables: &mut BTreeSet<Observable>,
    changed: &[&str],
    new: &Symbol,
    new_lines: &[&str],
) {
    let Some(re) = CLASS.as_ref() else { return };
    // Any class built on a changed line counts, a plain Error too.
    if !changed
        .iter()
        .any(|l| matches(&THROWS, l) && re.is_match(l))
    {
        return;
    }
    let body = new_lines
        .iter()
        .skip((new.line as usize).saturating_sub(1))
        .take((new.end_line.saturating_sub(new.line) + 1) as usize);
    for line in body.filter(|l| matches(&THROWS, l) || matches(&RETURNS, l)) {
        for c in re.captures_iter(line) {
            if specific(&c[1]) {
                observables.insert(Observable::Class(c[1].to_owned()));
            }
        }
    }
}

/// A class whose readers can tell this value from others: not a built-in one, which
/// `instanceof Error` or `instanceof Response` matches whatever was thrown.
fn specific(class: &str) -> bool {
    !matches!(
        class,
        "Error" | "TypeError" | "RangeError" | "Exception" | "Object" | "Response" | "Request"
    )
}

fn matches(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_some_and(|r| r.is_match(text))
}

/// The strings a line writes that read as text a reader could match: more than one word.
fn strings(line: &str) -> BTreeSet<String> {
    let Some(re) = STRING.as_ref() else {
        return BTreeSet::new();
    };
    re.captures_iter(line)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| m.as_str().trim().to_owned())
        .filter(|s| s.contains(' ') && !s.contains("${") && !s.contains('{'))
        .collect()
}

/// The statement a changed line is part of, when it throws or returns: from the line that
/// starts it (up to four lines before) to where its brackets close (up to twelve lines), so a
/// value's status on the next line is part of the value. Otherwise the line alone.
fn statement(source: &[&str], line: u32) -> String {
    let at = (line as usize).saturating_sub(1);
    let Some(own) = source.get(at) else {
        return String::new();
    };
    let starts = |i: usize| {
        source
            .get(i)
            .is_some_and(|t| matches(&THROWS, t) || matches(&RETURNS, t))
    };
    let Some(start) = (at.saturating_sub(4)..=at).rev().find(|&i| starts(i)) else {
        return (*own).to_owned();
    };
    let mut depth = 0i32;
    let mut end = start;
    for (i, text) in source.iter().enumerate().skip(start).take(12) {
        for c in text.chars() {
            match c {
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                _ => {}
            }
        }
        end = i;
        if depth <= 0 {
            break;
        }
    }
    // The statement closed before this line: the line is not part of it.
    if end < at {
        return (*own).to_owned();
    }
    source[start..=end].join("\n")
}

/// The statements of `new` (and of `old`, the declaration it was) that the change touches.
fn statements(
    new: &Symbol,
    new_lines: &[&str],
    old: Option<(&Symbol, &str)>,
    lines: &Lines,
) -> Vec<String> {
    let within = |s: &Symbol, l: u32| (s.line..=s.end_line).contains(&l);
    let mut out: Vec<String> = lines
        .added
        .iter()
        .filter(|(l, _)| within(new, *l))
        .map(|(l, _)| statement(new_lines, *l))
        .collect();
    if let Some((old, source)) = old {
        let old_lines: Vec<&str> = source.split('\n').collect();
        out.extend(
            lines
                .removed
                .iter()
                .filter(|(l, _)| within(old, *l))
                .map(|(l, _)| statement(&old_lines, *l)),
        );
    }
    out.dedup();
    out
}

/// The last line of a declaration's head: where its body opens, within a few lines.
fn head_end(source: &[&str], symbol: &Symbol) -> u32 {
    let first = symbol.line;
    (first..=symbol.end_line.min(first + 10))
        .find(|&l| {
            let text = source.get(l as usize - 1).map_or("", |t| t.trim_end());
            text.contains('{') || text.ends_with(':') || text.ends_with("=>") || text.ends_with('=')
        })
        .unwrap_or(first)
}

/// What changed in `new` (its file's `new_source`), against `old` (in `old_source`) when it
/// was there before, from the file's changed `lines`.
pub(super) fn read(
    new: &Symbol,
    new_source: &str,
    old: Option<(&Symbol, &str)>,
    lines: &Lines,
) -> Reading {
    let new_lines: Vec<&str> = new_source.split('\n').collect();
    let new_head = (new.line, head_end(&new_lines, new));
    let added: Vec<&str> = lines
        .added
        .iter()
        .filter(|(l, _)| (new.line..=new.end_line).contains(l))
        .map(|(_, t)| t.as_str())
        .collect();
    let mut signature = lines
        .added
        .iter()
        .any(|(l, _)| (new_head.0..=new_head.1).contains(l));
    // Not there before under this name: its uses are new, read as a signature.
    let mut removed: Vec<&str> = Vec::new();
    if let Some((old, source)) = old {
        let old_lines: Vec<&str> = source.split('\n').collect();
        let head = (old.line, head_end(&old_lines, old));
        signature |= lines
            .removed
            .iter()
            .any(|(l, _)| (head.0..=head.1).contains(l));
        removed = lines
            .removed
            .iter()
            .filter(|(l, _)| (old.line..=old.end_line).contains(l))
            .map(|(_, t)| t.as_str())
            .collect();
    } else {
        signature = true;
    }
    // Each changed line as the statement it is part of: a thrown value's status may sit on a
    // line the change left alone.
    let statements = statements(new, &new_lines, old, lines);
    let changed: Vec<&str> = statements.iter().map(String::as_str).collect();
    let throws = changed.iter().any(|l| matches(&THROWS, l));
    let returns = changed
        .iter()
        .any(|l| matches(&RETURNS, l) && !matches(&THROWS, l));
    let was: BTreeSet<String> = removed.iter().flat_map(|l| strings(l)).collect();
    let is: BTreeSet<String> = added.iter().flat_map(|l| strings(l)).collect();
    let literal = was != is;
    let mut kinds = Vec::new();
    for (on, kind) in [
        (signature, ChangeKind::Signature),
        (throws, ChangeKind::Throws),
        (returns, ChangeKind::Returns),
        (literal, ChangeKind::Literal),
    ] {
        if on {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        kinds.push(ChangeKind::Body);
    }
    let mut observables: BTreeSet<Observable> = BTreeSet::new();
    let valued = changed
        .iter()
        .filter(|l| matches(&THROWS, l) || matches(&RETURNS, l));
    for line in valued {
        if let Some(re) = STATUS.as_ref() {
            for c in re.captures_iter(line) {
                if let Some(n) = c.get(1).or_else(|| c.get(2)) {
                    observables.insert(Observable::Status(n.as_str().to_owned()));
                }
            }
        }
        if matches(&THROWS, line) {
            if let Some(re) = CLASS.as_ref() {
                for c in re.captures_iter(line) {
                    if specific(&c[1]) {
                        observables.insert(Observable::Class(c[1].to_owned()));
                    }
                }
            }
        }
    }
    sibling_classes(&mut observables, &changed, new, &new_lines);
    // A content type is what changed only where its own line did: one the statement carries
    // unchanged (a header beside a changed body) would list every reader of application/json.
    if throws || returns {
        if let Some(re) = CONTENT_TYPE.as_ref() {
            for line in added.iter().chain(&removed) {
                for m in re.find_iter(line) {
                    observables.insert(Observable::ContentType(m.as_str().to_owned()));
                }
            }
        }
    }
    // Strings matter where they changed, or ride on a changed thrown or returned value.
    let texts: BTreeSet<&String> = if throws || returns {
        was.union(&is).collect()
    } else {
        was.symmetric_difference(&is).collect()
    };
    for t in texts {
        let typed = CONTENT_TYPE.as_ref().is_some_and(|r| r.is_match(t));
        if !typed {
            observables.insert(Observable::Text(t.clone()));
        }
    }
    Reading {
        kinds,
        observables: observables.into_iter().take(MOST_OBSERVABLES).collect(),
    }
}
