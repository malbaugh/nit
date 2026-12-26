//! Writes the page's TypeScript for the wire types, `web/shared/server/wire.ts`.

use crate::typescript::Declarations;

use super::{
    AgentRun, AiRuns, AskThread, AuthStatus, CoReview, CodeChange, FileCategory, FileContents, Job,
    LiveEvent, PatchFile, Prefs, ReviewData, SecurityVerdict, Side,
};

#[cfg(test)]
const HEADER: &str = "// Written by `cargo test -p nit-app wire` from crates/nit-app/src/types.rs: change the Rust, never this file.\n\
                      import type { GitHubState } from \"./github\";\n";

/// What `wire.ts` declares: the files that name these types import them from it.
#[must_use]
pub fn declarations() -> Declarations {
    let mut types = Declarations::default();
    // What the page asks for or hears: the types they name come with them. `FileCategory` is
    // named only in a field's written type, and `CodeChange` only inlined in `LiveEvent`.
    types
        .add::<ReviewData>()
        .add::<FileContents>()
        .add::<PatchFile>()
        .add::<AskThread>()
        .add::<CoReview>()
        .add::<SecurityVerdict>()
        .add::<Prefs>()
        .add::<AuthStatus>()
        .add::<AiRuns>()
        .add::<Job>()
        .add::<AgentRun>()
        .add::<LiveEvent>()
        .add::<FileCategory>()
        .add::<CodeChange>()
        .add::<Side>();
    types
}

#[test]
fn wire_ts_is_written_from_the_rust_types() {
    let defaults = serde_json::to_string_pretty(&Prefs::default()).unwrap();
    let now = format!(
        "{HEADER}\n{}\nexport const DEFAULT_PREFS: Prefs = {defaults};\n",
        declarations().written()
    );
    crate::typescript::write_or_fail("web/shared/server/wire.ts", &now);
}
