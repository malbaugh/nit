//! Reading the checkout: a file's lines or its declarations, and searching its text.

use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use super::text::places;
use super::Engine;
use crate::guidelines::is_guideline_file;

/// A file's declarations, a line each: `first-last kind name`.
pub(super) fn outline(path: &str, found: &Value) -> String {
    let Some(symbols) = found["new"].as_array() else {
        return format!(
            "nit can't read {path}: it isn't in the working tree, or nit has no grammar for it."
        );
    };
    let mut out = String::new();
    for s in symbols {
        let (kind, name) = (s["kind"].as_str(), s["name"].as_str());
        let _ = writeln!(
            out,
            "{path}:{}-{} {} {}",
            s["line"],
            s["endLine"],
            kind.unwrap_or("?"),
            name.unwrap_or("?")
        );
    }
    out
}

/// The biggest file `read` reads: past it, search finds the place.
const MOST_FILE_BYTES: u64 = 4_000_000;

/// Lines `start..=end` (1-based) of the checkout's `path`, numbered. Refuses a path that leaves
/// the checkout (through a symlink too) and git's own files. A guideline file, which the pull
/// request may have rewritten, is read as `base` has it; with no base, refused. Each path is
/// judged as written and as it really is.
pub(super) async fn read_file(
    root: &Path,
    path: &str,
    start: Option<u64>,
    end: Option<u64>,
    base: Option<&str>,
) -> Result<String, String> {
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
            let lines = numbered(&text, start, end)
                .unwrap_or_else(|count| format!("It has {count} lines.\n"));
            return Ok(format!(
                "({relative} as {base} has it: the project's rules, not the change's copy)\n{lines}"
            ));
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
    let text = String::from_utf8_lossy(&bytes);
    Ok(numbered(&text, start, end).unwrap_or_else(|count| format!("{path} has {count} lines.")))
}

/// Lines `start..=end` (1-based) of `text`, numbered; or how many it has, for a range past them.
fn numbered(text: &str, start: Option<u64>, end: Option<u64>) -> Result<String, usize> {
    let count = text.lines().count();
    let line =
        |n: Option<u64>, or: usize| n.map_or(or, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let (first, last) = (line(start, 1).max(1), line(end, count).min(count));
    if first > last {
        return Err(count);
    }
    let width = last.to_string().len();
    let mut out = String::new();
    for (n, text) in (1..)
        .zip(text.lines())
        .skip(first - 1)
        .take(last + 1 - first)
    {
        let _ = writeln!(out, "{n:>width$}  {text}");
    }
    Ok(out)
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

/// `grep`, and for a quoted string with no match as written, the same string as code may quote
/// it, saying which matched.
pub(super) async fn grep(engine: &Arc<dyn Engine>, query: &str, regex: bool) -> String {
    if let Some(said) = engine.grep(query, regex).await {
        return said;
    }
    if !regex {
        for other in requoted(query) {
            if let Some(again) = engine.grep(&other, false).await {
                return format!("No matches for {query} as written; for {other}:\n{again}");
            }
        }
    }
    format!(
        "No matches for {}.",
        serde_json::to_string(query).unwrap_or_default()
    )
}

/// A structural search's answer: how many places, in which languages, then the places.
pub(super) fn shaped(pattern: &str, found: Result<Value, String>) -> Result<String, String> {
    let found = found.map_err(|why| pattern_help(pattern, &why))?;
    let results = found["results"].as_array().map_or(0, Vec::len);
    let langs: Vec<&str> = found["langs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if results == 0 {
        return Ok(format!(
            "Nothing has the shape {pattern} ({} files that could hold it read, as {}). A metavariable takes one node ($A) or any number ($$$); a literal must match exactly.",
            found["parsed"],
            if langs.is_empty() { "no language".into() } else { langs.join(", ") }
        ));
    }
    let more = if found["truncated"] == true {
        "(more match: narrow with scope)\n"
    } else {
        ""
    };
    Ok(format!(
        "{results} place{} with the shape {pattern} ({}):\n{}{more}",
        if results == 1 { "" } else { "s" },
        langs.join(", "),
        places(&found["results"])
    ))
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
        assert_eq!(
            read("a.rs", Some(2), Some(3)).await.unwrap(),
            "2  two\n3  three\n"
        );
        assert_eq!(
            read("a.rs", None, None).await.unwrap(),
            "1  one\n2  two\n3  three\n"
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
