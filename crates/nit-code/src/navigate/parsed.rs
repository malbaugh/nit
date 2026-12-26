//! A file nit-core has read: its symbols, its identifiers and its import statements.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

use nit_core::{EngineError, Lang, ModuleShape, Symbol, IDENTIFIER_FIELDS as FIELDS};
use tokio::sync::OnceCell;

use super::blocking;

/// One file read by nit-core: one parse for the symbols, one more (on first use) for its
/// identifiers.
pub struct Parsed {
    pub(super) lang: Lang,
    pub(super) source: String,
    pub(super) symbols: Vec<Symbol>,
    /// `None` where the language has no outline query: the definitions are the outline.
    pub(super) outline: Option<Vec<Symbol>>,
    pub(super) shape: ModuleShape,
    /// (local, original) for names imported under another name (`nit_core::Analysis`).
    pub(super) aliases: Vec<(String, String)>,
    pub(super) ids: OnceCell<Ids>,
    /// For each of `symbols`, whether another holds it.
    pub(super) nested: OnceLock<Vec<bool>>,
    /// Python's and Rust's import statements ([`import_statements`]).
    statements: OnceLock<Vec<(u32, u32, String)>>,
    /// Where each line starts in the source.
    line_starts: OnceLock<Vec<usize>>,
}

/// Every identifier, [`FIELDS`] numbers each (see `nit_core::identifiers`).
pub(super) struct Ids {
    pub(super) table: Vec<u32>,
}

impl Ids {
    /// The identifiers on 1-based `line`, in order.
    pub(super) fn on(&self, line: u32) -> impl Iterator<Item = &[u32; FIELDS]> {
        let row = line.wrapping_sub(1);
        // Rows are sorted: the first identifier on or after the row, by binary search.
        let (mut lo, mut hi) = (0, self.table.len() / FIELDS);
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            if self.table[mid * FIELDS] < row {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        self.table[lo * FIELDS..]
            .as_chunks::<FIELDS>()
            .0
            .iter()
            .take_while(move |e| e[0] == row)
    }
}

/// The words of `text` that could be names, each with its column in UTF-16 units.
pub(super) fn words_in(text: &str) -> Vec<(String, u32)> {
    let mut words = Vec::new();
    let (mut word, mut start, mut col) = (String::new(), 0, 0);
    for c in text.chars().chain(std::iter::once('\n')) {
        if c.is_alphanumeric() || c == '_' {
            if word.is_empty() {
                start = col;
            }
            word.push(c);
        } else if !word.is_empty() {
            let word = std::mem::take(&mut word);
            if !word.starts_with(|c: char| c.is_numeric()) {
                words.push((word, start));
            }
        }
        col += if c.len_utf16() == 2 { 2 } else { 1 };
    }
    words
}

pub(super) fn content_hash(lang: Lang, source: &str) -> u64 {
    let mut h = DefaultHasher::new();
    lang.name().hash(&mut h);
    source.hash(&mut h);
    h.finish()
}

impl Parsed {
    /// # Errors
    /// When the grammar fails to load or the parse is abandoned.
    pub fn analyze(lang: Lang, source: String) -> Result<Self, EngineError> {
        let a = nit_core::analyze(&source, lang)?;
        Ok(Self {
            lang,
            symbols: a.definitions,
            outline: a.outline,
            shape: a.shape.unwrap_or_default(),
            aliases: a.aliases,
            source,
            ids: OnceCell::new(),
            nested: OnceLock::new(),
            statements: OnceLock::new(),
            line_starts: OnceLock::new(),
        })
    }

    /// Line `line` (1-based) without its newline, or nothing past the end.
    pub(super) fn line(&self, line: u32) -> &str {
        let starts = self.line_starts.get_or_init(|| {
            std::iter::once(0)
                .chain(self.source.match_indices('\n').map(|(i, _)| i + 1))
                .collect()
        });
        let row = line.wrapping_sub(1) as usize;
        let Some(&start) = starts.get(row) else {
            return "";
        };
        let end = starts.get(row + 1).map_or(self.source.len(), |e| e - 1);
        &self.source[start..end]
    }

    /// The text of identifier `entry` of [`Ids`].
    fn id_text(&self, entry: &[u32]) -> String {
        let units: Vec<u16> = self
            .line(entry[0].saturating_add(1))
            .encode_utf16()
            .skip(entry[1] as usize)
            .take(entry[2] as usize)
            .collect();
        String::from_utf16_lossy(&units)
    }

    /// For each of its symbols, whether another with other lines holds it.
    pub(super) fn nested(&self) -> &[bool] {
        self.nested.get_or_init(|| nit_core::nested(&self.symbols))
    }

    fn statements(&self) -> &[(u32, u32, String)] {
        self.statements
            .get_or_init(|| import_statements(&self.source, self.lang))
    }

    pub fn outline(&self) -> &[Symbol] {
        self.outline.as_deref().unwrap_or(&self.symbols)
    }

    pub(super) async fn ids(self: &Arc<Self>) -> &Ids {
        self.ids_by(nit_core::identifiers).await
    }

    /// The identifiers as `read` finds them. A pass that fails reads as no identifiers and is
    /// not kept, so the next asks again.
    pub(super) async fn ids_by(
        self: &Arc<Self>,
        read: fn(&str, Lang) -> Result<Vec<u32>, EngineError>,
    ) -> &Ids {
        static NONE: Ids = Ids { table: Vec::new() };
        self.ids
            .get_or_try_init(|| async {
                let me = Arc::clone(self);
                blocking(move || {
                    Ok(Ids {
                        table: read(&me.source, me.lang)?,
                    })
                })
                .await
            })
            .await
            .unwrap_or(&NONE)
    }

    pub async fn identifier_at(self: &Arc<Self>, line: u32, col: u32) -> Option<String> {
        let ids = self.ids().await;
        let mut on = ids.on(line).take_while(|e| e[1] <= col);
        on.find(|e| col < e[1] + e[2]).map(|e| self.id_text(e))
    }

    /// Every identifier on the line with its column, in order: a name used twice is there twice,
    /// so a pointer on either one finds it.
    pub async fn identifiers_on_line(self: &Arc<Self>, line: u32) -> Vec<(String, u32)> {
        let ids = self.ids().await;
        ids.on(line).map(|e| (self.id_text(e), e[1])).collect()
    }

    /// For `ns.name` on the line, `ns`.
    pub async fn namespace_of(self: &Arc<Self>, line: u32, name: &str) -> Option<String> {
        let ids = self.ids().await;
        let entry = ids
            .on(line)
            .find(|e| e[3] != 0 && self.id_text(&e[..]) == name)?;
        let at = (entry[3] as usize - 1) * FIELDS;
        ids.table.get(at..at + FIELDS).map(|ns| self.id_text(ns))
    }

    /// The last import of `local` (a later one wins, as in a JavaScript Map).
    pub(super) fn import(&self, local: &str) -> Option<&nit_core::Import> {
        self.shape.imports.iter().rev().find(|i| i.local == local)
    }

    /// Whether the module brings `name` in from another: an import of it, or an
    /// `export { name } from` that passes it on. In Python and Rust, an import statement that
    /// names it or takes everything (`*`).
    pub(super) fn brings_in(&self, name: &str) -> bool {
        if !self.lang.is_js_like() {
            return self
                .statements()
                .iter()
                .any(|(_, _, text)| text.contains('*') || has_word(text, name));
        }
        self.import(name).is_some()
            || self.shape.reexports.iter().any(|r| {
                r.names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|(_, imported)| imported == name))
            })
    }

    /// Whether `line` is in an import statement (`import`, `export … from`, Python's
    /// `from … import (…)`, Rust's `use`); in another language, whether it starts like one.
    pub(super) fn imports_on(&self, line: u32) -> bool {
        let within = |(first, last): (u32, u32)| (first..=last).contains(&line);
        if self.lang.is_js_like() {
            return self.shape.import_lines.iter().copied().any(within);
        }
        if matches!(self.lang, Lang::Python | Lang::Rust) {
            // In source order and apart: the first that ends on or after the line.
            let statements = self.statements();
            let at = statements.partition_point(|(_, last, _)| *last < line);
            return statements.get(at).is_some_and(|(first, ..)| *first <= line);
        }
        crate::tokendiff::starts_like_import(self.line(line))
    }
}

/// Line `line` (1-based) of `text`, or nothing past its end.
#[must_use]
pub fn line_of(text: &str, line: u32) -> &str {
    text.split('\n')
        .nth(line.saturating_sub(1) as usize)
        .unwrap_or_default()
}

/// Whether `text` holds `name` as a whole word.
pub(super) fn has_word(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(word)
            && !text[at + name.len()..].chars().next().is_some_and(word)
    })
}

/// A Python or Rust file's import statements, `(first line, last line, text)`: Python's
/// `import …` and `from … import …` (a parenthesized list or a `\` runs on), Rust's `use …;`.
pub(super) fn import_statements(source: &str, lang: Lang) -> Vec<(u32, u32, String)> {
    let starts = |t: &str| match lang {
        Lang::Python => t.starts_with("import ") || t.starts_with("from "),
        // `use`, `pub use`, `pub(crate) use`.
        Lang::Rust => {
            let t = t.strip_prefix("pub").map_or(t, |rest| {
                rest.strip_prefix('(')
                    .and_then(|r| r.split_once(')'))
                    .map_or(rest, |(_, after)| after)
                    .trim_start()
            });
            t.starts_with("use ")
        }
        _ => false,
    };
    let ends = |all: &str| match lang {
        Lang::Rust => all.contains(';'),
        _ => all.matches('(').count() <= all.matches(')').count() && !all.ends_with('\\'),
    };
    let lines: Vec<&str> = source.split('\n').collect();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < lines.len() {
        if !starts(lines[at].trim_start()) {
            at += 1;
            continue;
        }
        let first = at;
        let mut text = lines[at].trim_end().to_owned();
        while !ends(&text) && at + 1 < lines.len() {
            at += 1;
            text.push(' ');
            text.push_str(lines[at].trim());
        }
        let line = |i: usize| u32::try_from(i + 1).unwrap_or(u32::MAX);
        out.push((line(first), line(at), text));
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    /// Asked about every line of a long file, its import statements are read once.
    #[test]
    fn a_long_files_imports_are_read_once_for_every_question() {
        let source = (0..5_000).fold(String::new(), |mut source, i| {
            let _ = writeln!(source, "import m{i}\nx{i} = 1");
            source
        });
        let parsed = Parsed::analyze(Lang::Python, source).unwrap();
        assert!((1..=10_000).all(|line| parsed.imports_on(line) == (line % 2 == 1)));
        assert!(!parsed.imports_on(10_001));
        assert!((0..5_000)
            .step_by(50)
            .all(|i| parsed.brings_in(&format!("m{i}"))));
    }

    /// Languages without an import grammar here go by how the line starts.
    #[test]
    fn a_line_that_starts_like_an_import_is_one() {
        let ruby = Parsed::analyze(Lang::Ruby, "require_relative 'x'\nx = 1\n".to_owned()).unwrap();
        assert!(ruby.imports_on(1));
        assert!(!ruby.imports_on(2));
        let cs = Parsed::analyze(Lang::CSharp, "using System;\nuser = 1;\n".to_owned()).unwrap();
        assert!(cs.imports_on(1));
        assert!(!cs.imports_on(2));
    }
}
