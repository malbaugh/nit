//! Writes the page's TypeScript for what nit says of GitHub, `web/shared/server/github.ts`.

use nit_app::typescript::{write_or_fail, Declarations};

use super::read::GitHubAccount;
use super::types::{Posted, ReviewEvent};
use super::State;

#[test]
fn github_ts_is_written_from_the_rust_types() {
    let mut types = Declarations::default();
    types
        .add::<State>()
        .add::<Posted>()
        .add::<ReviewEvent>()
        .add::<GitHubAccount>();
    let now = format!(
        "// Written by `cargo test -p nit-repo github_ts` from crates/nit-repo/src/github: change the Rust, never this file.\n\
         import type {{ Side }} from \"./wire\";\n\n{}",
        types.written()
    );
    write_or_fail("web/shared/server/github.ts", &now);
}
