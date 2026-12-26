//! The page's TypeScript for what nit-code answers, `web/shared/server/code.ts`.

use nit_app::typescript::Declarations;

use crate::{rating, tokendiff};

/// What `code.ts` declares: the files that name these types import them from it.
#[must_use]
pub fn declarations() -> Declarations {
    let mut types = Declarations::default();
    types
        .importing("./wire", &nit_app::types::wire::declarations())
        .add::<rating::Rating>()
        .add::<tokendiff::TokenDiff>()
        .add::<super::impact::Answered>()
        .add::<super::search::Location>()
        .add::<super::search::Outlined>()
        .add::<super::search::SearchResult>();
    types
}

#[test]
fn code_ts_is_written_from_the_rust_types() {
    let types = declarations();
    let now = format!(
        "// Written by `cargo test -p nit-code code_ts` from crates/nit-code/src: change the Rust, never this file.\n{}\n{}",
        types.imports(),
        types.written()
    );
    nit_app::typescript::write_or_fail("web/shared/server/code.ts", &now);
}
