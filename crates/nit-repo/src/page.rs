//! The page's TypeScript for what nit reads of the repository, `web/shared/server/repo.ts`.

use nit_app::typescript::Declarations;

use crate::{config, git, lockfile, merge, packages, people, proposals, resolve};

/// What `repo.ts` declares: the files that name these types import them from it.
#[must_use]
pub fn declarations() -> Declarations {
    let mut types = Declarations::default();
    types
        .add::<git::Commit>()
        .add::<git::CommitSize>()
        .add::<git::Blame>()
        .add::<git::Branch>()
        .add::<config::CommandSettings>()
        .add::<people::FileExperts>()
        .add::<people::Suggestions>()
        .add::<people::LineAuthors>()
        .add::<merge::Conflict>()
        .add::<lockfile::Changes>()
        .add::<packages::Problem>()
        .add::<resolve::Operation>()
        .add::<resolve::UnmergedKind>()
        .add::<resolve::Staged>()
        .add::<resolve::Made>()
        .add::<proposals::Checks>()
        .add::<proposals::Remade>();
    types
}

#[test]
fn repo_ts_is_written_from_the_rust_types() {
    let now = format!(
        "// Written by `cargo test -p nit-repo repo_ts` from crates/nit-repo/src: change the Rust, never this file.\n\n{}",
        declarations().written()
    );
    nit_app::typescript::write_or_fail("web/shared/server/repo.ts", &now);
}
