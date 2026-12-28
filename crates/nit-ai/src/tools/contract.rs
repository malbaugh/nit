//! The data each tool that reads answers with, as TypeScript: `data.d.ts` beside this file, written
//! from the Rust types by its test. A program that calls the tools (code mode) is told these
//! types; the MCP answer an agent reads stays the text.

use std::fmt::Write;

use nit_app::typescript::Declarations;
use ts_rs::{Config, TS};

use super::{checks, diff, impact, plan, read, source, symbol};

/// The type of each tool's data, by the tool's name: the tool's own types are declared with
/// [`declarations`].
fn tools(cfg: &Config) -> Vec<(&'static str, String)> {
    fn name<T: TS>(cfg: &Config) -> String {
        T::ident(cfg)
    }
    vec![
        ("impact", name::<impact::Impact>(cfg)),
        ("diff", name::<diff::Diff>(cfg)),
        (
            "read",
            format!(
                "{} | {}",
                name::<read::FileLines>(cfg),
                name::<read::Outline>(cfg)
            ),
        ),
        (
            "symbol",
            format!(
                "{{ definition?: {}; uses?: {}; callers?: {}; type?: {} }}",
                name::<symbol::Definition>(cfg),
                name::<symbol::Uses>(cfg),
                name::<symbol::Callers>(cfg),
                name::<symbol::TypeDocs>(cfg)
            ),
        ),
        (
            "search",
            format!(
                "{} | {} | {}",
                name::<read::TextFound>(cfg),
                name::<read::FilesFound>(cfg),
                name::<read::Shaped>(cfg)
            ),
        ),
        ("checks", name::<checks::Ci>(cfg)),
        ("source", name::<source::Package>(cfg)),
        ("guideline", name::<plan::Guideline>(cfg)),
    ]
}

/// Every type the tools' data names.
fn declarations() -> Declarations {
    let mut types = Declarations::default();
    types
        .add::<impact::Impact>()
        .add::<diff::Diff>()
        .add::<read::FileLines>()
        .add::<read::Outline>()
        .add::<symbol::Definition>()
        .add::<symbol::Uses>()
        .add::<symbol::Callers>()
        .add::<symbol::TypeDocs>()
        .add::<read::TextFound>()
        .add::<read::FilesFound>()
        .add::<read::Shaped>()
        .add::<checks::Ci>()
        .add::<source::Package>()
        .add::<plan::Guideline>();
    types
}

/// `data.d.ts`: the tools' types, then each tool's data with the notes every answer has.
fn written() -> String {
    let cfg = Config::new().with_large_int("number");
    let mut out = String::from(
        "// Written by `cargo test -p nit-ai data_d_ts` from crates/nit-ai/src/tools: change the Rust, never this file.\n\n",
    );
    out.push_str(&declarations().written());
    out.push_str(
        "\n/**\n * Each tool's data, by its name. `notes`: what the answer came with (a language server\n * loading or off, a line moved to where the name is) and why a part that failed did.\n */\nexport type ToolData = {\n",
    );
    for (tool, data) in tools(&cfg) {
        let _ = writeln!(out, "  {tool}: ({data}) & {{ notes: string[] }};");
    }
    out.push_str("};\n");
    out
}

#[test]
fn data_d_ts_is_written_from_the_rust_types() {
    nit_app::typescript::write_or_fail("crates/nit-ai/src/tools/data.d.ts", &written());
}
