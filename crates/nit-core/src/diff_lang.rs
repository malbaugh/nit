//! What a file's diff is read with: a grammar per language, and the rules of that grammar the
//! syntax diff needs (which nodes are brackets, strings and whole atoms).

use std::cell::RefCell;

use ast_grep_core::tree_sitter::LanguageExt;
use ast_grep_language::SupportLang;
use tree_sitter::Parser;

use crate::{EngineError, Lang};

/// The languages a diff can be read in: every grammar ast-grep bundles.
pub use ast_grep_language::SupportLang as DiffLang;

/// What the syntax diff reads a file with: one of ast-grep's grammars, or SQL or Zig, which
/// ast-grep has none for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffSyntax {
    Grammar(DiffLang),
    Sql,
    Zig,
}

impl DiffSyntax {
    pub(crate) fn language(self) -> tree_sitter::Language {
        match self {
            Self::Grammar(lang) => lang.get_ts_language(),
            Self::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Self::Zig => tree_sitter_zig::LANGUAGE.into(),
        }
    }
}

impl From<DiffLang> for DiffSyntax {
    fn from(lang: DiffLang) -> Self {
        Self::Grammar(lang)
    }
}

/// What a file's diff is read with, by its name; `None` when nit has no grammar for it.
#[must_use]
pub fn diff_syntax(path: &str) -> Option<DiffSyntax> {
    match Lang::from_path(path) {
        Some(Lang::Sql) => return Some(DiffSyntax::Sql),
        Some(Lang::Zig) => return Some(DiffSyntax::Zig),
        _ => {}
    }
    diff_language(path).map(DiffSyntax::Grammar)
}

/// The language nit reads a file in for a diff, by its name: the outline's choice where it has
/// one (a `.h` is C++ there), else ast-grep's.
#[must_use]
pub fn diff_language(path: &str) -> Option<DiffLang> {
    use ast_grep_core::Language;
    Lang::from_path(path)
        .and_then(|lang| {
            Some(match lang {
                Lang::TypeScript => DiffLang::TypeScript,
                Lang::Tsx => DiffLang::Tsx,
                Lang::JavaScript => DiffLang::JavaScript,
                Lang::Python => DiffLang::Python,
                Lang::Go => DiffLang::Go,
                Lang::Rust => DiffLang::Rust,
                Lang::Java => DiffLang::Java,
                Lang::CSharp => DiffLang::CSharp,
                Lang::Ruby => DiffLang::Ruby,
                Lang::Php => DiffLang::Php,
                Lang::Cpp => DiffLang::Cpp,
                Lang::Shell => DiffLang::Bash,
                Lang::Css => DiffLang::Css,
                // Not one of ast-grep's: the diff reads it through [`diff_syntax`].
                Lang::Sql | Lang::Zig => return None,
            })
        })
        .or_else(|| DiffLang::from_path(path))
}

/// Parses with this thread's parser for diffs.
pub(crate) fn parse(source: &str, lang: DiffSyntax) -> Result<tree_sitter::Tree, EngineError> {
    thread_local! {
        static PARSER: RefCell<Parser> = RefCell::new(Parser::new());
    }
    PARSER.with_borrow_mut(|parser| {
        parser
            .set_language(&lang.language())
            .map_err(|source| EngineError::DiffLanguage {
                lang: format!("{lang:?}"),
                source,
            })?;
        parser.parse(source, None).ok_or(EngineError::Parse)
    })
}

/// Which nodes a language's grammar makes into what. Every language pairs `()`, `[]` and `{}`;
/// strings are compared word by word; other atoms whole.
pub(crate) struct Config {
    pub(crate) delimiters: &'static [(&'static str, &'static str)],
    pub(crate) strings: &'static [&'static str],
    pub(crate) atoms: &'static [&'static str],
}

const BRACKETS: &[(&str, &str)] = &[("(", ")"), ("[", "]"), ("{", "}")];

pub(crate) fn config(lang: DiffSyntax) -> Config {
    use SupportLang as L;
    let lang = match lang {
        DiffSyntax::Grammar(lang) => lang,
        // A literal is a string or a number; a keyword, a name and a comment are leaves already.
        DiffSyntax::Sql => {
            return Config {
                delimiters: BRACKETS,
                strings: &["literal"],
                atoms: &[],
            }
        }
        // `@import` is one name, not an `@` and a word.
        DiffSyntax::Zig => {
            return Config {
                delimiters: BRACKETS,
                strings: &["string", "multiline_string"],
                atoms: &["character", "builtin_identifier"],
            }
        }
    };
    let (strings, atoms): (&[&str], &[&str]) = match lang {
        L::Bash => (
            &["string", "raw_string", "heredoc_body"],
            &["simple_expansion"],
        ),
        L::C => (&["string_literal"], &["char_literal"]),
        L::CSharp => (
            &["string_literal", "verbatim_string_literal"],
            &["character_literal", "modifier"],
        ),
        L::Css => (
            &["string_value"],
            &["integer_value", "float_value", "color_value"],
        ),
        L::Elixir => (&["string"], &["sigil"]),
        L::Go => (&["interpreted_string_literal", "raw_string_literal"], &[]),
        L::Hcl => (&["string_lit", "heredoc_template"], &[]),
        L::Html => (
            &["quoted_attribute_value", "raw_text", "text"],
            &["doctype", "tag_name"],
        ),
        L::Java => (
            &["string_literal"],
            &[
                "bool",
                "boolean_type",
                "integral_type",
                "floating_point_type",
                "void_type",
            ],
        ),
        L::JavaScript => (&["string", "template_string", "jsx_text"], &["regex"]),
        L::TypeScript | L::Tsx => (
            &["string", "template_string", "jsx_text"],
            &["regex", "predefined_type"],
        ),
        L::Json | L::Lua | L::Python => (&["string"], &[]),
        L::Kotlin => (&["string_literal"], &["nullable_type", "character_literal"]),
        L::Nix => (&["string_expression", "indented_string_expression"], &[]),
        L::Php => (&["string", "encapsed_string"], &[]),
        L::Ruby => (&["string", "heredoc_body"], &["regex"]),
        L::Cpp | L::Rust => (&["string_literal", "raw_string_literal"], &["char_literal"]),
        L::Scala => (&["string", "interpolated_string_expression"], &[]),
        L::Solidity => (
            &["string", "hex_string_literal", "unicode_string_literal"],
            &[],
        ),
        L::Swift => (&["line_string_literal"], &[]),
        L::Yaml => (
            &[
                "string_scalar",
                "double_quote_scalar",
                "single_quote_scalar",
                "block_scalar",
            ],
            &[],
        ),
        L::Haskell | L::Markdown => (&[], &[]),
        L::Dart => (&["string_literal"], &["character_literal"]),
        L::Zig => (
            &["string", "multiline_string"],
            &["character", "builtin_identifier"],
        ),
    };
    let delimiters: &[(&str, &str)] = match lang {
        L::Html => &[
            ("<", ">"),
            ("<!", ">"),
            ("<!--", "-->"),
            ("(", ")"),
            ("[", "]"),
            ("{", "}"),
        ],
        _ => BRACKETS,
    };
    Config {
        delimiters,
        strings,
        atoms,
    }
}
