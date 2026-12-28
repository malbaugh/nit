//! Reading the checkout: a file's lines or its declarations, and searching its text.

use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use nit_code::navigate::{FoundFile, Hits};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::text::{places, typed, Place, Said};
use super::Engine;
use crate::guidelines::is_guideline_file;

/// One declaration of a file, and the lines it spans.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default, rename_all = "camelCase")]
pub struct Declaration {
    pub name: String,
    /// "function", "class", "method", "type"…
    pub kind: String,
    pub line: u64,
    pub end_line: u64,
}

/// A file's declarations: `read` of a path with no lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Outline {
    pub path: String,
    /// None when nit can't read the file: it isn't in the working tree, or nit has no grammar
    /// for it.
    pub declarations: Option<Vec<Declaration>>,
}

impl Outline {
    /// From nit's reading of the file's declarations (`Question::Symbols`).
    pub(super) fn of(path: &str, found: &Value) -> Self {
        Self {
            path: path.to_owned(),
            declarations: found["new"].is_array().then(|| typed(&found["new"])),
        }
    }

    /// A line each: `path:first-last kind name`.
    pub(super) fn said(&self) -> Said {
        let path = &self.path;
        let Some(declarations) = &self.declarations else {
            return Said::new(
                self,
                format!(
                    "nit can't read {path}: it isn't in the working tree, or nit has no grammar for it."
                ),
            );
        };
        let or_unknown = |s: &str| if s.is_empty() { "?" } else { s }.to_owned();
        let mut out = String::new();
        for d in declarations {
            let _ = writeln!(
                out,
                "{path}:{}-{} {} {}",
                d.line,
                d.end_line,
                or_unknown(&d.kind),
                or_unknown(&d.name)
            );
        }
        Said::new(self, out)
    }
}

/// One line of a file, by its number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Line {
    pub line: u64,
    pub text: String,
}

/// Lines of a file: `read` of a path with lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct FileLines {
    /// The file, from the checkout's top.
    pub path: String,
    /// The lines asked for that the file has, in order: none for a range past its end.
    pub lines: Vec<Line>,
    /// How many lines the file has.
    pub total: usize,
    /// A guideline file, which the pull request may have rewritten, is read as the base branch
    /// has it: the branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub base: Option<String>,
}

impl FileLines {
    /// The lines numbered; for a range past the end, how many there are.
    pub(super) fn text(&self) -> String {
        let numbered = numbered(&self.lines);
        match &self.base {
            Some(base) => format!(
                "({} as {base} has it: the project's rules, not the change's copy)\n{}",
                self.path,
                numbered.unwrap_or_else(|| format!("It has {} lines.\n", self.total))
            ),
            None => numbered.unwrap_or_else(|| format!("{} has {} lines.", self.path, self.total)),
        }
    }
}

/// The biggest file `read` reads: past it, search finds the place.
const MOST_FILE_BYTES: u64 = 4_000_000;

/// Lines `start..=end` (1-based) of the checkout's `path`. Refuses a path that leaves the
/// checkout (through a symlink too) and git's own files. A guideline file, which the pull
/// request may have rewritten, is read as `base` has it; with no base, refused. Each path is
/// judged as written and as it really is.
pub(super) async fn read_file(
    root: &Path,
    path: &str,
    start: Option<u64>,
    end: Option<u64>,
    base: Option<&str>,
) -> Result<FileLines, String> {
    let outside = || format!("{path} is not a file of this repository.");
    let full = nit_repo::git::safe_path(root, path).map_err(|_| outside())?;
    let real = nit_repo::git::real_of(&full);
    let real_root = nit_repo::git::real_of(root);
    for inside in [full.strip_prefix(root), real.strip_prefix(&real_root)] {
        let Ok(inside) = inside else { continue };
        let relative = inside.to_string_lossy();
        if is_guideline_file(&relative) {
            let Some(base) = base else {
                return Err(format!("{path} is a guideline file, not read here."));
            };
            let text = nit_repo::git::read_at_ref(root, base, &relative)
                .await
                .ok()
                .flatten()
                .ok_or_else(|| {
                    format!("{base} has no {relative}: the change adds it, so its rules aren't the project's yet.")
                })?;
            return Ok(FileLines {
                base: Some(base.to_owned()),
                ..lines_of(&relative, &text, start, end)
            });
        }
        let first = inside.components().next();
        if first.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
            return Err(outside());
        }
    }
    let size = tokio::fs::metadata(&real)
        .await
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or_else(|| format!("{path} is not a file here."))?
        .len();
    if size > MOST_FILE_BYTES {
        return Err(format!(
            "{path} is {size} bytes, too big to read: grep it instead."
        ));
    }
    let bytes = tokio::fs::read(&real)
        .await
        .map_err(|e| format!("{path}: {e}"))?;
    if bytes.contains(&0) {
        return Err(format!("{path} is not text."));
    }
    Ok(lines_of(path, &String::from_utf8_lossy(&bytes), start, end))
}

/// Lines `start..=end` (1-based) of `path`'s `text`.
fn lines_of(path: &str, text: &str, start: Option<u64>, end: Option<u64>) -> FileLines {
    let total = text.lines().count();
    let line =
        |n: Option<u64>, or: usize| n.map_or(or, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let (first, last) = (line(start, 1).max(1), line(end, total).min(total));
    let lines = (1..)
        .zip(text.lines())
        .skip(first - 1)
        .take((last + 1).saturating_sub(first))
        .map(|(line, text)| Line {
            line,
            text: text.to_owned(),
        })
        .collect();
    FileLines {
        path: path.to_owned(),
        lines,
        total,
        base: None,
    }
}

/// Lines numbered, aligned on the widest number; none for no lines.
fn numbered(lines: &[Line]) -> Option<String> {
    let width = lines.last()?.line.to_string().len();
    let mut out = String::new();
    for Line { line, text } in lines {
        let _ = writeln!(out, "{line:>width$}  {text}");
    }
    Some(out)
}

/// A quoted string as code may write it instead: the other quotes, then none.
fn requoted(query: &str) -> Vec<String> {
    let Some(start) = query.find(['"', '\'']) else {
        return Vec::new();
    };
    let quote = &query[start..=start];
    let (head, rest) = query.split_at(start);
    let Some(inner) = rest[1..].strip_suffix(quote).filter(|i| !i.is_empty()) else {
        return Vec::new();
    };
    let other = if quote == "\"" { "'" } else { "\"" };
    vec![
        format!("{head}{other}{inner}{other}"),
        format!("{head}{inner}"),
    ]
}

/// What a search of the text found: `search` with `find`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct TextFound {
    #[serde(flatten)]
    pub hits: Hits,
    /// A quoted text found nowhere as written is searched for as code may quote it instead: the
    /// text the lines were found for, when it was one of those.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub requoted: Option<String>,
}

impl TextFound {
    /// The lines found, or that none were for `asked`.
    pub(super) fn said(&self, asked: &str) -> Said {
        let text = match &self.requoted {
            _ if self.hits.hits.is_empty() => format!("No matches for {asked}."),
            Some(other) => format!(
                "No matches for {asked} as written; for {other}:\n{}",
                hits_text(&self.hits)
            ),
            None => hits_text(&self.hits),
        };
        Said::new(self, text)
    }
}

/// Lines found as an agent reads them: by file, definitions marked, `path:line` on each (the
/// next call's `at`), a note when there's more. Several texts: each one's tally first, and which
/// of them each line holds.
fn hits_text(found: &Hits) -> String {
    let mut out = Vec::new();
    if let Some(e) = &found.regex_error {
        out.push(format!("Not a valid regex, searched as text: {e}"));
    }
    if !found.tallies.is_empty() {
        let tally: Vec<String> = found
            .tallies
            .iter()
            .map(|t| {
                let quoted = serde_json::to_string(&t.text).unwrap_or_default();
                let s = |n: usize| if n == 1 { "" } else { "s" };
                match (t.lines, t.files) {
                    (0, _) => format!("{quoted}: none"),
                    (l, f) => format!("{quoted}: {l} line{} in {f} file{}", s(l), s(f)),
                }
            })
            .collect();
        out.push(tally.join("; "));
    }
    for hit in &found.hits {
        let def = if hit.definition { " [def]" } else { "" };
        let tags = if hit.holds.is_empty() {
            String::new()
        } else {
            format!(" [{}]", hit.holds.join(", "))
        };
        out.push(format!(
            "{}:{}{tags}{def}: {}",
            hit.path, hit.line, hit.text
        ));
    }
    if found.more {
        out.push("(more matches: narrow with scope, \"src/\" or \"*.ts\")".into());
    }
    out.join("\n")
}

/// `grep`, and for a quoted string with no match as written, the same string as code may quote
/// it.
pub(super) async fn grep(
    engine: &Arc<dyn Engine>,
    query: &str,
    regex: bool,
) -> Result<Said, String> {
    let found = engine.grep(query, regex).await?;
    if !found.hits.is_empty() || regex {
        let quoted = serde_json::to_string(query).unwrap_or_default();
        return Ok(TextFound {
            hits: found,
            requoted: None,
        }
        .said(&quoted));
    }
    for other in requoted(query) {
        let again = engine.grep(&other, false).await?;
        if !again.hits.is_empty() {
            return Ok(TextFound {
                hits: again,
                requoted: Some(other),
            }
            .said(query));
        }
    }
    let quoted = serde_json::to_string(query).unwrap_or_default();
    Ok(TextFound {
        hits: found,
        requoted: None,
    }
    .said(&quoted))
}

/// Files found by name: `search` with `files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct FilesFound {
    /// Recently used and changed files first.
    pub files: Vec<FoundFile>,
}

impl FilesFound {
    /// A path a line, with git's word for it unless it is clean.
    pub(super) fn said(&self, query: &str) -> Said {
        if self.files.is_empty() {
            let quoted = serde_json::to_string(query).unwrap_or_default();
            return Said::new(self, format!("No files match {quoted}."));
        }
        let lines: Vec<String> = self
            .files
            .iter()
            .map(|f| match f.status.as_str() {
                "clean" => f.path.clone(),
                status => format!("{} ({status})", f.path),
            })
            .collect();
        Said::new(self, lines.join("\n"))
    }
}

/// Code found by its shape: `search` with `pattern`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(default)]
pub struct Shaped {
    pub pattern: String,
    /// The places with the shape.
    // Nit's reading of the code calls them `results`, and `more` `truncated`.
    #[serde(alias = "results")]
    pub places: Vec<Place>,
    /// The languages the pattern was read as.
    pub langs: Vec<String>,
    /// How many files that could hold it were read.
    pub parsed: u64,
    /// More places have the shape than are listed.
    #[serde(alias = "truncated")]
    pub more: bool,
}

/// A structural search's answer: how many places, in which languages, then the places.
pub(super) fn shaped(pattern: &str, found: Result<Value, String>) -> Result<Said, String> {
    let found = found.map_err(|why| pattern_help(pattern, &why))?;
    let found = Shaped {
        pattern: pattern.to_owned(),
        ..typed(&found)
    };
    let results = found.places.len();
    let text = if results == 0 {
        format!(
            "Nothing has the shape {pattern} ({} files that could hold it read, as {}). A metavariable takes one node ($A) or any number ($$$); a literal must match exactly.",
            found.parsed,
            if found.langs.is_empty() { "no language".into() } else { found.langs.join(", ") }
        )
    } else {
        let more = if found.more {
            "(more match: narrow with scope)\n"
        } else {
            ""
        };
        format!(
            "{results} place{} with the shape {pattern} ({}):\n{}{more}",
            if results == 1 { "" } else { "s" },
            found.langs.join(", "),
            places(&found.places)
        )
    };
    Ok(Said::new(&found, text))
}

/// A pattern that didn't parse, said with what a pattern is and examples a reviewer uses.
fn pattern_help(pattern: &str, why: &str) -> String {
    format!(
        "search: the pattern {pattern:?} isn't code nit can read ({why}). Write it as the code looks, whole (balanced brackets, a full statement or expression), with $A for one node and $$$ for any number. Examples: TypeScript `throw new Response($$$)`, `catch ($E) {{ $$$ }}`, `$X.status === 429`, `postReceipt($A, $B)`, `process.env.$KEY`; Python `raise $E($$$)`; Rust `$X.unwrap()`. Name the language with lang when the pattern alone doesn't say (\"lang\": \"tsx\")."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_file_reads_the_checkouts_lines_and_nothing_outside_it_or_a_guideline() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join(".claude/rules")).unwrap();
        std::fs::write(root.join("a.rs"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(root.join("AGENTS.md"), "rule").unwrap();
        std::fs::write(root.join(".claude/rules/x.md"), "rule").unwrap();
        std::fs::write(dir.path().join("x"), "secret").unwrap();
        std::os::unix::fs::symlink(dir.path().join("x"), root.join("out")).unwrap();
        std::os::unix::fs::symlink(root.join("AGENTS.md"), root.join("notes.md")).unwrap();

        let read = |path: &'static str, start, end| read_file(&root, path, start, end, None);
        let two = read("a.rs", Some(2), Some(3)).await.unwrap();
        assert_eq!(two.text(), "2  two\n3  three\n");
        assert_eq!(
            (two.lines[0].line, two.lines[0].text.as_str(), two.total),
            (2, "two", 3)
        );
        assert_eq!(
            read("a.rs", None, None).await.unwrap().text(),
            "1  one\n2  two\n3  three\n"
        );
        let past = read("a.rs", Some(9), Some(12)).await.unwrap();
        assert_eq!(
            (past.lines.len(), past.text()),
            (0, "a.rs has 3 lines.".into())
        );
        for refused in [
            "../x",
            "out",
            "AGENTS.md",
            "src/../AGENTS.md",
            "notes.md",
            ".claude/rules/x.md",
        ] {
            let why = read(refused, None, None).await.unwrap_err();
            assert!(!why.contains("secret"), "{refused}: {why}");
        }
        assert!(is_guideline_file("docs/agents.md") && !is_guideline_file("src/a.rs"));
    }

    /// A program reads the lines and the declarations as data, and the agent the same as text.
    #[test]
    fn an_outline_is_its_declarations_and_says_when_nit_cant_read_the_file() {
        let found = serde_json::json!({"new": [{"name": "run", "kind": "function", "line": 3, "endLine": 9}]});
        let said = Outline::of("src/a.rs", &found).said();
        assert_eq!(said.text, "src/a.rs:3-9 function run\n");
        assert_eq!(
            said.data,
            serde_json::json!({"path": "src/a.rs", "declarations": [{"name": "run", "kind": "function", "line": 3, "endLine": 9}]})
        );
        let unread = Outline::of("a.bin", &Value::Null).said();
        assert!(
            unread.text.starts_with("nit can't read a.bin"),
            "{}",
            unread.text
        );
        assert_eq!(unread.data["declarations"], Value::Null);
    }

    #[test]
    fn a_text_search_says_each_lines_texts_and_each_texts_tally() {
        use nit_code::navigate::{Hit, Tally};
        let found = TextFound {
            hits: Hits {
                hits: vec![Hit {
                    path: "src/client.ts".into(),
                    line: 1,
                    text: "if (res.status === 429) retry();".into(),
                    definition: false,
                    holds: vec!["status === 429".into()],
                }],
                tallies: vec![
                    Tally {
                        text: "status === 429".into(),
                        lines: 1,
                        files: 1,
                    },
                    Tally {
                        text: "instanceof Response".into(),
                        lines: 0,
                        files: 0,
                    },
                ],
                more: true,
                regex_error: None,
            },
            requoted: None,
        };
        let said = found.said("x");
        assert_eq!(
            said.text,
            "\"status === 429\": 1 line in 1 file; \"instanceof Response\": none\nsrc/client.ts:1 [status === 429]: if (res.status === 429) retry();\n(more matches: narrow with scope, \"src/\" or \"*.ts\")"
        );
        assert_eq!(
            said.data["hits"][0]["holds"],
            serde_json::json!(["status === 429"])
        );
        assert_eq!(said.data["more"], true);
        let none = TextFound {
            hits: Hits::default(),
            requoted: None,
        }
        .said("\"gone\"");
        assert_eq!(none.text, "No matches for \"gone\".");
        assert_eq!(none.data, serde_json::json!({"hits": [], "more": false}));
    }

    #[test]
    fn a_quoted_query_is_tried_in_the_other_quotes_then_none() {
        assert_eq!(
            requoted("src/ \"Not found\""),
            ["src/ 'Not found'", "src/ Not found"]
        );
        assert_eq!(requoted("'x'"), ["\"x\"", "x"]);
        assert!(requoted("plain").is_empty() && requoted("\"open").is_empty());
    }
}
