//! The page's outline, definitions, references and search.

use ahash::AHashMap as HashMap;
use std::sync::{Arc, LazyLock};

use nit_core::{GrepOptions, Lang, Symbol, Words};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};

use nit_app::types::Side;

use super::{blocking, cut, line_of, side_by_side, too_big, words_in, Navigator, Parsed};

/// The most places a structural search lists: the agent narrows with scope past it.
pub(super) const MOST_SHAPED: usize = 400;

/// Leaves out of `out` what a name in `path` can't mean: declarations in other languages, when its
/// own has one, and a stylesheet's, but for a script (`styles.card`) or another stylesheet.
pub(super) fn keep_own_language(out: &mut Vec<Location>, path: &str) {
    let Some(here) = Lang::from_path(path) else {
        return;
    };
    let own = |l: &Location| Lang::from_path(&l.path).is_none_or(|t| here.shares_names_with(t));
    if out.iter().any(own) {
        out.retain(own);
    } else if !here.is_js_like() {
        out.retain(|l| Lang::from_path(&l.path) != Some(Lang::Css));
    }
}

/// A definition found by a grammar's tags query, as the outline lists it. Lines are 1-based.
#[derive(Debug, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "Symbol")
)]
#[serde(rename_all = "camelCase")]
pub(super) struct Outlined {
    name: String,
    /// function, method, class, interface, module, type, constant… (the query's capture name)
    kind: &'static str,
    line: u32,
    start_col: u32,
    end_line: u32,
    end_col: u32,
    name_line: u32,
    name_col: u32,
    /// Whether the file exports it, where the language's syntax says (JavaScript, TypeScript,
    /// Go, Rust, Java, C#). Unset elsewhere, and for tests and nested JS/TS symbols.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    exported: Option<bool>,
}

pub(super) fn symbol_json(s: &Symbol) -> Value {
    json!(Outlined {
        name: s.name.clone(),
        kind: s.kind,
        line: s.line,
        start_col: s.start_col,
        end_line: s.end_line,
        end_col: s.end_col,
        name_line: s.name_line,
        name_col: s.name_col,
        exported: s.exported,
    })
}

/// A place in the repo, for definitions and references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub path: String,
    pub line: u32,
    pub col: u32,
    /// The line's text, trimmed.
    pub text: String,
    /// The file is part of this review's diff.
    pub in_diff: bool,
    /// The line itself was added or changed in this diff.
    pub changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub kind: Option<&'static str>,
    /// The definition's code (up to ~15 lines), when this is a definition.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub snippet_start: Option<u32>,
    /// Set on a place only the base has: a declaration the change removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub side: Option<Side>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional = nullable))]
    pub removed: bool,
}

/// Uses of a name, split into lines this diff changed and lines it didn't. Matches in files nit
/// has no grammar for can't be checked; they're apart, as `text`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Uses {
    pub changed: Vec<Location>,
    pub untouched: Vec<Location>,
    pub text: Vec<Location>,
    pub truncated: bool,
}

/// Where `name` is declared local to the function around `line` of `file`, if it is.
pub(super) async fn local_place(file: &Arc<Parsed>, line: u32, name: &str) -> Option<(u32, u32)> {
    let (file, wanted) = (Arc::clone(file), name.to_owned());
    blocking(move || nit_core::local_definition(&file.source, file.lang, line, &wanted))
        .await
        .ok()
        .flatten()
}

pub(super) static TEST_PATH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(^|[/.])(tests?|specs?|__tests__|__mocks__|fixtures?)([/.]|$)").ok()
});

pub(super) fn is_test(path: &str) -> bool {
    TEST_PATH.as_ref().is_some_and(|re| re.is_match(path))
}

/// Search options from `/api/search`.
pub struct SearchOptions {
    pub regex: bool,
    pub case_sensitive: bool,
    pub after: Option<String>,
}

impl Navigator {
    pub async fn symbols(&self, path: &str, prev: Option<&str>, include_old: bool) -> Value {
        let old = async {
            if include_old {
                self.parsed(prev.unwrap_or(path), Side::Deletions).await
            } else {
                None
            }
        };
        let (now, old) = tokio::join!(self.parsed(path, Side::Additions), old);
        let outline = |p: Option<Arc<Parsed>>| {
            p.map(|p| p.outline().iter().map(symbol_json).collect::<Vec<_>>())
        };
        json!({"new": outline(now), "old": outline(old)})
    }

    /// Files anywhere in the repo by fuzzy name or path, for the palette. Best matches first.
    pub async fn files(&self, query: &str) -> Value {
        let query = query.to_owned();
        let hits = (self.index.ask(move |finder| finder.files(&query, 40)))
            .await
            .unwrap_or_default();
        json!(hits.into_iter().map(|f| f.path).collect::<Vec<_>>())
    }

    pub async fn identifiers(&self, path: &str, side: Side, line: u32) -> Value {
        let Some(p) = self.parsed(path, side).await else {
            return json!([]);
        };
        let ids = p.identifiers_on_line(line).await;
        json!(ids
            .into_iter()
            .map(|(name, col)| json!({"name": name, "col": col}))
            .collect::<Vec<_>>())
    }

    pub async fn identifier_at(
        &self,
        path: &str,
        side: Side,
        line: u32,
        col: u32,
    ) -> Option<String> {
        self.parsed(path, side)
            .await?
            .identifier_at(line, col)
            .await
    }

    /// The words on a line of a file nit has no grammar for, with their columns: what a language
    /// server can be asked about. Letters, digits and `_` only: where a language allows more in a
    /// name (`foo-bar` in Nix), each part still stands inside it, so the server finds the whole.
    pub async fn words(&self, path: &str, side: Side, line: u32) -> Vec<(String, u32)> {
        let Some(source) = self.source(path, side).await.filter(|s| !too_big(s)) else {
            return Vec::new();
        };
        words_in(line_of(&source, line))
    }

    /// Places a language server gave, as the page's locations: a place that names a declaration gets its kind and snippet, as nit's own
    /// definitions do.
    pub async fn locations(
        &self,
        places: &[nit_lsp::code_intel::Place],
        patch: &str,
        definitions: bool,
    ) -> Vec<Location> {
        let info = self.diff_info(patch).await;
        let mut out = Vec::new();
        // A server's answer names the same few files many times: each is read once.
        let mut files: HashMap<&str, Result<Arc<Parsed>, String>> = HashMap::new();
        for place in places {
            if !files.contains_key(place.path.as_str()) {
                let file = match self.parsed(&place.path, Side::Additions).await {
                    Some(file) => Ok(file),
                    // Not a language nit reads: the line's text is all there is.
                    None => Err(self
                        .source(&place.path, Side::Additions)
                        .await
                        .unwrap_or_default()),
                };
                files.insert(&place.path, file);
            }
            let (file, text) = match &files[place.path.as_str()] {
                Ok(file) => (Some(file), file.source.as_str()),
                Err(text) => (None, text.as_str()),
            };
            let declared = file.filter(|_| definitions).and_then(|file| {
                file.symbols
                    .iter()
                    .find(|s| s.name_line == place.line && s.name_col == place.col)
            });
            out.push(declared.map_or_else(
                || {
                    let line =
                        file.map_or_else(|| line_of(text, place.line), |f| f.line(place.line));
                    info.location(&place.path, place.line, place.col, line)
                },
                |sym| info.definition(&place.path, sym, text),
            ));
        }
        out
    }

    /// The column of `name` on `line`, when the page named the identifier rather than pointing at it.
    pub async fn column_of(&self, path: &str, side: Side, line: u32, name: &str) -> Option<u32> {
        let file = self.parsed(path, side).await?;
        file.identifiers_on_line(line)
            .await
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, col)| col)
    }

    /// The `Location`s defining `name`, nearest to `path` first. An imported name is followed
    /// through its import to the one place it's declared. Otherwise: the current file first,
    /// then files in the diff, then nearest by path.
    #[allow(clippy::similar_names, reason = "the server's names")]
    pub async fn definition(
        &self,
        name: &str,
        path: &str,
        side: Side,
        line: u32,
        patch: &str,
    ) -> Vec<Location> {
        let info = self.diff_info(patch).await;
        // A local of the function around the line shadows anything of the same name, unless the
        // name there is only ever a member (`obj.helper`, `$this->helper`, `A::helper`).
        let here = self.parsed(path, side).await;
        let bare = here.as_ref().is_some_and(|h| {
            let text = h.line(line);
            text.match_indices(name).any(|(at, _)| {
                let before = &text[..at];
                !(before.ends_with('.') || before.ends_with("->") || before.ends_with("::"))
            })
        });
        if let Some(here) = here.filter(|_| bare) {
            if let Some((at, col)) = local_place(&here, line, name).await {
                return vec![info.location(path, at, col, here.line(at))];
            }
        }
        if let Some(via) = self.through_imports(name, path, side, line).await {
            return vec![info.definition(&via.path, &via.sym, &via.file.source)];
        }
        // A name imported under another one (`use a::b as c`) is looked for as the original.
        // In Zig the import is itself a constant (`const c = a.b;`): one the file declares as
        // anything else is its own.
        let original = self.parsed(path, side).await.and_then(|here| {
            if here
                .symbols
                .iter()
                .any(|s| s.name == name && s.kind != "constant")
            {
                return None;
            }
            here.aliases
                .iter()
                .find(|(local, _)| local == name)
                .map(|(_, original)| original.clone())
        });
        let name = original.as_deref().unwrap_or(name);
        let mut out: Vec<Location> = Vec::new();
        let add = |out: &mut Vec<Location>, file: &str, sym: &Symbol, text: &str| {
            if !out
                .iter()
                .any(|l| l.path == file && l.line == sym.name_line)
            {
                out.push(info.definition(file, sym, text));
            }
        };
        // The current file as the reader sees it (either side of the diff), then the rest of the repo.
        if let Some(here) = self.parsed(path, side).await {
            for sym in here.symbols.iter().filter(|s| s.name == name) {
                add(&mut out, path, sym, &here.source);
            }
        }
        let (wanted, fallback) = (name.to_owned(), out.is_empty());
        let found = (self.index)
            .ask(move |finder| finder.definitions(&wanted, fallback))
            .await
            .unwrap_or_default();
        let mut texts: HashMap<String, Option<String>> = HashMap::new();
        for d in found {
            if !texts.contains_key(&d.path) {
                let text = self.source(&d.path, Side::Additions).await;
                texts.insert(d.path.clone(), text);
            }
            if let Some(Some(text)) = texts.get(&d.path) {
                add(&mut out, &d.path, &d.symbol, text);
            }
        }
        let from: Vec<u16> = path.encode_utf16().collect();
        let shared = |a: &str| {
            a.encode_utf16()
                .zip(&from)
                .take_while(|(x, y)| x == *y)
                .count()
        };
        self.drop_re_exports(&mut out, name).await;
        keep_own_language(&mut out, path);
        // JavaScript's localeCompare, approximated as case-insensitive, then byte order.
        out.sort_by(|a, b| {
            (b.path == path)
                .cmp(&(a.path == path))
                .then(is_test(&a.path).cmp(&is_test(&b.path)))
                .then(b.in_diff.cmp(&a.in_diff))
                .then(shared(&b.path).cmp(&shared(&a.path)))
                .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }

    /// Leaves out of `out` the constants that only pass another's declaration on under the same
    /// name (Zig's `pub const deep = a.deep;`): a re-export leads to the declaration, when that
    /// was found too.
    pub(super) async fn drop_re_exports(&self, out: &mut Vec<Location>, name: &str) {
        if out.len() < 2 {
            return;
        }
        let mut passes_on = Vec::with_capacity(out.len());
        for l in out.iter() {
            let file = self.parsed(&l.path, Side::Additions).await;
            passes_on.push(file.is_some_and(|f| {
                f.aliases
                    .iter()
                    .any(|(local, original)| local == name && original == name)
            }));
        }
        if passes_on.contains(&false) {
            let mut keep = passes_on.into_iter().map(|p| !p);
            out.retain(|_| keep.next().unwrap_or(true));
        }
    }

    /// Uses of `name` in code (not comments or strings).
    pub async fn references(&self, name: &str, patch: &str) -> Uses {
        self.references_among(&Arc::default(), name, patch).await
    }

    /// [`Self::references`] of each of `names`, in order, found together.
    pub async fn references_each(&self, names: &[&str], patch: &str) -> Vec<Uses> {
        let sought: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        let words = self.words_among(sought).await;
        let each: Vec<_> = (names.iter())
            .map(|n| self.references_among(&words, n, patch))
            .collect();
        side_by_side(each).await
    }

    /// The lines that hold each of `names`, found together in one pass over the files.
    pub(super) async fn words_among(&self, names: Vec<String>) -> Arc<Words> {
        let words = (self.index)
            .ask(move |finder| finder.words(names.iter().map(String::as_str)))
            .await;
        Arc::new(words.unwrap_or_default())
    }

    pub(super) async fn references_among(
        &self,
        words: &Arc<Words>,
        name: &str,
        patch: &str,
    ) -> Uses {
        let info = self.diff_info(patch).await;
        let (words, wanted, in_diff) =
            (Arc::clone(words), name.to_owned(), Arc::clone(&info.names));
        let mut found = (self.index)
            .ask(move |finder| finder.references_among(&words, &wanted, &in_diff))
            .await
            .unwrap_or_default();
        // A line that has the name twice is listed once.
        found
            .items
            .dedup_by(|b, a| a.path == b.path && a.line == b.line);
        let (mut changed, mut untouched, mut text) = (Vec::new(), Vec::new(), Vec::new());
        for r in found.items {
            let loc = Location {
                kind: r.definition.then_some("definition"),
                ..info.location(&r.path, r.line, r.col, &r.text)
            };
            if r.written.is_none() {
                text.push(loc);
            } else if loc.changed {
                changed.push(loc);
            } else {
                untouched.push(loc);
            }
        }
        Uses {
            changed,
            untouched,
            text,
            truncated: found.truncated,
        }
    }

    /// Where code has the shape of `pattern` (ast-grep's: `throw new Response($$$)`,
    /// `$X.status === 429`), in `lang` or every language it parses as:
    /// `{ results, truncated, langs, parsed }`, each place marked when this diff changed it.
    /// Only the files holding the pattern's longest literal word are parsed.
    ///
    /// # Errors
    /// When the pattern parses as no language tried, or `lang` isn't one nit reads.
    pub async fn shaped(
        &self,
        pattern: &str,
        lang: Option<&str>,
        scope: &[String],
        patch: &str,
    ) -> Result<Value, String> {
        let lang = match lang.filter(|l| !l.is_empty()) {
            Some(l) => Some(
                l.parse::<nit_core::DiffLang>()
                    .map_err(|_| format!("nit doesn't read {l:?}: say typescript, tsx, javascript, python, rust, go, java, ruby, …"))?,
            ),
            None => None,
        };
        let info = self.diff_info(patch).await;
        let pattern = pattern.to_owned();
        // Only files the scope keeps are parsed: a path prefix or `*.ext`, `!` to leave out.
        let (out, within): (Vec<String>, Vec<String>) =
            scope.iter().cloned().partition(|r| r.starts_with('!'));
        let keeps = move |path: &str| {
            let fits = |rule: &str| match rule.strip_prefix("*.") {
                Some(ext) => path.ends_with(&format!(".{ext}")),
                None => path.starts_with(rule),
            };
            !out.iter().any(|r| fits(&r[1..]))
                && (within.is_empty() || within.iter().any(|r| fits(r)))
        };
        let found = (self.index)
            .ask(move |finder| finder.shaped(&pattern, lang, &keeps, MOST_SHAPED))
            .await?;
        let results: Vec<Location> = found
            .matches
            .iter()
            .map(|m| info.location(&m.path, m.line, m.col, &m.text))
            .collect();
        Ok(json!({
            "results": results,
            "truncated": found.truncated,
            "langs": found.langs,
            "parsed": found.parsed,
        }))
    }

    /// Repo-wide text search through fff's warm index, recently used files first. The query may
    /// start with fff's scopes (`*.ts`, `src/`). Lines are cut to 400 characters.
    pub async fn search(&self, query: &str, options: SearchOptions) -> Value {
        let none = json!(SearchResult::default());
        // The page cursor is where the last page stopped in the index.
        let offset = match options.after.as_deref().filter(|a| !a.is_empty()) {
            None => 0,
            Some(after) => match after.trim().parse::<u32>() {
                Ok(offset) => offset,
                Err(_) => return none,
            },
        };
        let grep = GrepOptions {
            regex: options.regex,
            smart_case: !options.case_sensitive,
            offset,
            page_size: 200,
            max_matches_per_file: 100,
            time_budget_ms: 1500,
            context: 2,
            classify_definitions: false,
        };
        let query = query.to_owned();
        let Ok(page) = self
            .index
            .ask(move |finder| finder.grep(&query, grep))
            .await
        else {
            return none;
        };
        let matches = page
            .matches
            .iter()
            .map(|m| {
                let text = cut(&m.text, 400);
                let length = text.encode_utf16().count();
                let lines =
                    |l: &[String]| l.iter().map(|l| cut(l, 400).to_owned()).collect::<Vec<_>>();
                SearchMatch {
                    path: m.path.clone(),
                    line: m.line,
                    text: text.to_owned(),
                    before: lines(&m.before),
                    after: lines(&m.after),
                    ranges: m
                        .ranges
                        .iter()
                        .filter(|(a, _)| (*a as usize) < length)
                        .map(|&(a, b)| [a, b])
                        .collect(),
                }
            })
            .collect();
        json!(SearchResult {
            matches,
            truncated: page.next != 0,
            next: (page.next != 0).then(|| page.next.to_string()),
            regex_error: page.regex_error.filter(|e| !e.is_empty()),
        })
    }
}

/// `/api/search`'s answer: a page of the lines that match.
#[derive(Debug, Default, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub(super) struct SearchResult {
    matches: Vec<SearchMatch>,
    /// More files are left to search; `next` is passed back for the next page.
    truncated: bool,
    next: Option<String>,
    /// Set when a regex didn't compile and the literal text was searched for instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    regex_error: Option<String>,
}

/// One line matching a repo-wide search. Columns and ranges count UTF-16 units.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub(super) struct SearchMatch {
    path: String,
    line: u32,
    text: String,
    /// Up to two lines either side, for the excerpt the match is shown in.
    before: Vec<String>,
    after: Vec<String>,
    ranges: Vec<[u32; 2]>,
}
