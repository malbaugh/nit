//! The languages nit reads, each with its grammar and compiled queries, built once per process.

use std::cell::RefCell;
use std::str::FromStr;
use std::sync::{Mutex, OnceLock, PoisonError};

use tree_sitter::{Language, Parser, Query, Tree};

use crate::EngineError;

// The tree-sitter queries, in crates/nit-core/queries.
macro_rules! scm {
    ($($file:literal),+) => {
        concat!($(include_str!(concat!("../queries/", $file, ".scm"))),+)
    };
}

const JS: &str = scm!("javascript", "javascript-extra");
const TS: &str = scm!(
    "javascript",
    "javascript-extra",
    "typescript",
    "typescript-extra"
);
const OUTLINE_TS: &str = scm!("outline-js", "outline-ts");
const OUTLINE_JS: &str = scm!("outline-js", "outline-js-only");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Rust,
    Java,
    CSharp,
    Ruby,
    Php,
    Cpp,
    Sql,
    Shell,
    Css,
    Zig,
}

impl Lang {
    pub const ALL: [Self; 15] = [
        Self::TypeScript,
        Self::Tsx,
        Self::JavaScript,
        Self::Python,
        Self::Go,
        Self::Rust,
        Self::Java,
        Self::CSharp,
        Self::Ruby,
        Self::Php,
        Self::Cpp,
        Self::Sql,
        Self::Shell,
        Self::Css,
        Self::Zig,
    ];

    /// nit's name for the grammar, as the page and the facts cache know it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.spec().name
    }

    /// The language of a file, by its extension.
    #[must_use]
    pub fn from_path(path: &str) -> Option<Self> {
        let (_, ext) = path.rsplit_once('.')?;
        let ext = ext.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|lang| lang.spec().extensions.contains(&ext.as_str()))
    }

    /// Everything nit knows of the language but its grammar: one arm per language, each fact
    /// named, so a new one is added here and the compiler asks for each.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per language, each a table row"
    )]
    pub const fn spec(self) -> &'static Spec {
        match self {
            Self::TypeScript => &Spec {
                name: "typescript",
                extensions: &["ts", "mts", "cts"],
                definitions: TS,
                outline: Some(OUTLINE_TS),
                exports: Some(scm!("exported-js")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: true,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::Tsx => &Spec {
                name: "tsx",
                extensions: &["tsx"],
                definitions: TS,
                outline: Some(OUTLINE_TS),
                exports: Some(scm!("exported-js")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: true,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::JavaScript => &Spec {
                name: "javascript",
                extensions: &["js", "mjs", "cjs", "jsx"],
                definitions: JS,
                outline: Some(OUTLINE_JS),
                exports: Some(scm!("exported-js")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: true,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::Python => &Spec {
                name: "python",
                extensions: &["py"],
                definitions: scm!("python"),
                outline: None,
                exports: Some(scm!("exported-python")),
                dots_into_modules: true,
                bare_methods: false,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: true,
                returns_last_expression: false,
                alias_node: Some("aliased_import"),
                quoted_names: false,
            },
            Self::Go => &Spec {
                name: "go",
                extensions: &["go"],
                definitions: scm!("go"),
                outline: None,
                exports: Some(scm!("exported-go")),
                dots_into_modules: true,
                bare_methods: false,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::Rust => &Spec {
                name: "rust",
                extensions: &["rs"],
                definitions: scm!("rust"),
                outline: None,
                exports: Some(scm!("exported-rust")),
                dots_into_modules: false,
                bare_methods: false,
                methods_are_called: true,
                locals_hide_calls: true,
                imports_every_name: true,
                returns_last_expression: true,
                alias_node: Some("use_as_clause"),
                quoted_names: false,
            },
            Self::Java => &Spec {
                name: "java",
                extensions: &["java"],
                definitions: scm!("java"),
                outline: None,
                exports: Some(scm!("exported-java")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: true,
                locals_hide_calls: false,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::CSharp => &Spec {
                name: "csharp",
                extensions: &["cs"],
                definitions: scm!("c-sharp"),
                outline: None,
                exports: Some(scm!("exported-c-sharp")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: Some("using_directive"),
                quoted_names: false,
            },
            Self::Ruby => &Spec {
                name: "ruby",
                extensions: &["rb"],
                definitions: scm!("ruby"),
                outline: None,
                exports: Some(scm!("exported-ruby")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: false,
                imports_every_name: false,
                returns_last_expression: true,
                alias_node: None,
                quoted_names: false,
            },
            Self::Php => &Spec {
                name: "php",
                extensions: &["php"],
                definitions: scm!("php"),
                outline: None,
                exports: Some(scm!("exported-php")),
                dots_into_modules: false,
                bare_methods: false,
                methods_are_called: true,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: Some("namespace_use_clause"),
                quoted_names: false,
            },
            Self::Cpp => &Spec {
                name: "cpp",
                extensions: &["cc", "cpp", "cxx", "hh", "hpp", "h"],
                definitions: scm!("cpp"),
                outline: None,
                exports: Some(scm!("exported-cpp")),
                dots_into_modules: false,
                bare_methods: true,
                methods_are_called: true,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            // Nothing in SQL, shell or CSS is kept from other files: a table, a function, a
            // rule is there for all, so none has exports.
            Self::Sql => &Spec {
                name: "sql",
                extensions: &["sql", "psql", "pgsql"],
                definitions: scm!("sql"),
                outline: None,
                exports: None,
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: true,
            },
            Self::Shell => &Spec {
                name: "shell",
                extensions: &["sh", "bash", "zsh"],
                definitions: scm!("shell"),
                outline: None,
                exports: None,
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::Css => &Spec {
                name: "css",
                extensions: &["css"],
                definitions: scm!("css"),
                outline: None,
                exports: None,
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: None,
                quoted_names: false,
            },
            Self::Zig => &Spec {
                name: "zig",
                extensions: &["zig"],
                definitions: scm!("zig"),
                outline: None,
                exports: Some(scm!("exported-zig")),
                dots_into_modules: true,
                bare_methods: true,
                methods_are_called: false,
                locals_hide_calls: true,
                imports_every_name: false,
                returns_last_expression: false,
                alias_node: Some("variable_declaration"),
                quoted_names: false,
            },
        }
    }

    pub(crate) fn language(self) -> Language {
        match self {
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Self::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Self::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Self::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Self::Shell => tree_sitter_bash::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
            Self::Zig => tree_sitter_zig::LANGUAGE.into(),
        }
    }

    /// TypeScript or JavaScript, in any spelling.
    #[must_use]
    pub const fn is_js_like(self) -> bool {
        matches!(self, Self::TypeScript | Self::Tsx | Self::JavaScript)
    }

    /// Whether code in this language can name what a file in `other` declares.
    #[must_use]
    pub const fn shares_names_with(self, other: Self) -> bool {
        self as u8 == other as u8 || (self.is_js_like() && other.is_js_like())
    }
}

impl FromStr for Lang {
    type Err = EngineError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|lang| lang.name() == name)
            .ok_or_else(|| EngineError::UnsupportedLanguage(name.to_owned()))
    }
}

/// What nit knows of one language ([`Lang::spec`]).
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is an independent, documented trait of a language, set by name in Lang::spec"
)]
pub struct Spec {
    pub name: &'static str,
    /// The extensions of its files, lowercase.
    pub extensions: &'static [&'static str],
    /// The query that finds its definitions.
    definitions: &'static str,
    /// The query for what a reader scans a file by, where that isn't the definitions.
    outline: Option<&'static str>,
    /// The query that marks what a file exports.
    exports: Option<&'static str>,
    /// Whether a name declared outside any type can be written after a `.`, with a module,
    /// package or namespace before it. Not where those are reached with `::` or a backslash.
    pub dots_into_modules: bool,
    /// Whether a method's name can stand on its own: the receiver left out, or in JavaScript
    /// and TypeScript the method taken out of its object (`const { start } = api`).
    pub bare_methods: bool,
    /// Whether a method named after a `.` or `->` is always called there: without the call the
    /// name is a field's.
    pub methods_are_called: bool,
    /// Whether a local hides a method of its name where the name is called. Not where a
    /// called name is always the method.
    pub locals_hide_calls: bool,
    /// Whether a name another file declares can be written on its own only once it is
    /// imported (`import`, `from … import`, `use`): a bare use in a file that neither declares
    /// nor imports it is something else. Not where a package or namespace shares names across
    /// files without one (Go, Java, C#), nor where everything loaded is global (Ruby, PHP, C).
    pub imports_every_name: bool,
    /// Whether a body's last expression is its value without `return` (Rust, Ruby): a changed
    /// line in the body can be the value callers get.
    pub returns_last_expression: bool,
    /// The node that imports a name under another (`use a::b as c`), outside JavaScript's module
    /// shape: none where the language can't.
    pub(crate) alias_node: Option<&'static str>,
    /// Whether names may be written in quotes that are not part of them (SQL's `"invoice"`).
    quoted_names: bool,
}

/// What a capture means to the symbol collector, resolved once so matching compares no strings.
#[derive(Clone, Copy)]
pub(crate) enum Role {
    Other,
    Name,
    /// The callee of a test block (`describe`, `it`…).
    Fn,
    /// The symbol's node; the kind is the capture name's suffix.
    Symbol(&'static str),
}

/// A query whose matches are symbols: `@definition.<kind>` or `@item.<kind>`, with a `@name`.
pub(crate) struct Tags {
    pub(crate) query: Query,
    /// By capture index.
    pub(crate) roles: Vec<Role>,
    /// The kind a later, more telling match may replace ("constant", "variable").
    pub(crate) weak: &'static str,
    /// Names may be written in quotes that are not part of them (SQL's `"invoice"`).
    pub(crate) quoted_names: bool,
}

/// The query that marks what a file exports (nit's exported-*.scm): `@exported` on a
/// declaration or its name, `@exported.name` on a name exported from elsewhere in the file.
pub(crate) struct Exports {
    pub(crate) query: Query,
    pub(crate) node: Option<u32>,
    pub(crate) name: Option<u32>,
}

pub(crate) struct Grammar {
    pub(crate) lang: Lang,
    pub(crate) exports: Option<Exports>,
    language: Language,
    pub(crate) definitions: Tags,
    pub(crate) outline: Option<Tags>,
}

/// A kind of symbol as the symbols carry it: one copy of each, for as long as nit runs. There are
/// a few dozen kinds.
pub(crate) fn symbol_kind(name: &str) -> &'static str {
    static KINDS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut kinds = KINDS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = kinds.iter().find(|k| **k == name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    kinds.push(leaked);
    leaked
}

fn tags(
    lang: Lang,
    language: &Language,
    source: &str,
    prefix: &str,
    weak: &'static str,
) -> Result<Tags, EngineError> {
    let query =
        Query::new(language, source).map_err(|source| EngineError::Query { lang, source })?;
    let roles = query
        .capture_names()
        .iter()
        .map(|name| match *name {
            "name" => Role::Name,
            "fn" => Role::Fn,
            _ => name
                .strip_prefix(prefix)
                .map_or(Role::Other, |kind| Role::Symbol(symbol_kind(kind))),
        })
        .collect();
    Ok(Tags {
        query,
        roles,
        weak,
        quoted_names: lang.spec().quoted_names,
    })
}

fn build(lang: Lang) -> Result<Grammar, EngineError> {
    let language = lang.language();
    let spec = lang.spec();
    let (definitions, outline) = (spec.definitions, spec.outline);
    let exports = spec
        .exports
        .map(|source| {
            let query = Query::new(&language, source)
                .map_err(|source| EngineError::Query { lang, source })?;
            Ok::<_, EngineError>(Exports {
                node: query.capture_index_for_name("exported"),
                name: query.capture_index_for_name("exported.name"),
                query,
            })
        })
        .transpose()?;
    Ok(Grammar {
        definitions: tags(lang, &language, definitions, "definition.", "constant")?,
        outline: outline
            .map(|source| tags(lang, &language, source, "item.", "variable"))
            .transpose()?,
        lang,
        exports,
        language,
    })
}

pub(crate) fn grammar(lang: Lang) -> Result<&'static Grammar, EngineError> {
    static GRAMMARS: [OnceLock<Grammar>; Lang::ALL.len()] =
        [const { OnceLock::new() }; Lang::ALL.len()];
    let cell = &GRAMMARS[lang as usize];
    if let Some(grammar) = cell.get() {
        return Ok(grammar);
    }
    // A failure isn't stored, so it is reported every time rather than once.
    let built = build(lang)?;
    Ok(cell.get_or_init(|| built))
}

/// Parses with this thread's parser: one allocation per thread, reused across files.
pub(crate) fn parse(grammar: &Grammar, source: &str) -> Result<Tree, EngineError> {
    thread_local! {
        static PARSER: RefCell<Parser> = RefCell::new(Parser::new());
    }
    PARSER.with_borrow_mut(|parser| {
        parser
            .set_language(&grammar.language)
            .map_err(|source| EngineError::Language {
                lang: grammar.lang,
                source,
            })?;
        parser.parse(source, None).ok_or(EngineError::Parse)
    })
}
