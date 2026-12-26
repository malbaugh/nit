//! The reading guide: its instructions, schema and prompt, and a saved guide fitted to the files
//! changed now.

use nit_app::types::GuideChapter;
use nit_code::patch::hunk_ranges;
use serde_json::Value;

use crate::prompt::{join, list, title_and_description, utf16_len, xml};

/// The largest patch (in characters) the guide's prompt carries whole.
const GUIDE_INLINE: usize = 80_000;

/// The most of a pull request's description the guide's prompt carries.
const GUIDE_DESCRIPTION: usize = 4_000;

pub const GUIDE_INSTRUCTIONS: &str = r#"A human is about to review this pull request file by file. Arrange its changed files into a reading order: a few chapters, each a handful of files that belong together, ordered so each chapter makes sense given the ones before it.

- Start with the heart of the change: the new or changed types, schema, API or core logic.
- Then what uses it: call sites, UI, wiring.
- Tests go with or right after the code they test. Generated files, lockfiles, config and docs go last.
- Every changed file appears in exactly one chapter, by its path as given.
- A chapter's title is a short noun phrase (at most six words). Its "why" is one sentence on what to look for there.
- Decide from the diff. Read a file only if the diff can't tell you what it's for."#;

/// `GUIDE_SCHEMA.schema`: what the reading guide returns.
#[must_use]
pub fn guide_schema() -> Value {
    crate::schema::strict::<crate::schema::Guide>()
}

/// The reading guide's prompt: the title, the description, and the diff (or its files).
#[must_use]
pub fn guide_prompt(patch: &str, title: Option<&str>, body: Option<&str>) -> String {
    let files: Vec<String> = hunk_ranges(patch).into_iter().map(|(p, _)| p).collect();
    let diff = if utf16_len(patch) <= GUIDE_INLINE {
        format!("<diff>\n{}\n</diff>", xml(patch))
    } else {
        format!(
            "<diff note=\"Too large to include. Read a file's diff with diff when its path doesn't say enough.\">\n{}\n</diff>",
            list(&files)
        )
    };
    join(&[
        title_and_description(title, body, GUIDE_DESCRIPTION),
        format!("Arrange these {} files into a reading order.", files.len()),
        diff,
    ])
}

/// A saved reading order fitted to the files changed now: unknown paths dropped, each file once,
/// and files it left out (or that changed in since) in a last chapter, so the guide covers them all.
#[must_use]
pub fn place_guide(chapters: &[GuideChapter], paths: &[String]) -> Vec<GuideChapter> {
    let mut left: Vec<&String> = Vec::new();
    for p in paths {
        if !left.contains(&p) {
            left.push(p);
        }
    }
    let mut out = Vec::new();
    for c in chapters {
        let mut files = Vec::new();
        for f in &c.files {
            if let Some(i) = left.iter().position(|l| *l == f) {
                left.remove(i);
                files.push(f.clone());
            }
        }
        if !files.is_empty() {
            out.push(GuideChapter {
                title: c.title.clone(),
                why: c.why.clone(),
                files,
            });
        }
    }
    if !left.is_empty() {
        out.push(GuideChapter {
            title: "Everything else".to_string(),
            why: "Files the guide doesn't place.".to_string(),
            files: left.into_iter().cloned().collect(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_keeps_each_changed_file_once_and_gathers_the_rest_last() {
        let ch = |title: &str, files: &[&str]| GuideChapter {
            title: title.to_string(),
            why: "w".to_string(),
            files: files.iter().map(|f| (*f).to_string()).collect(),
        };
        let paths: Vec<String> = ["a.ts", "b.ts", "c.tsx", "d.md"]
            .map(str::to_string)
            .to_vec();
        let out = place_guide(
            &[
                ch("Core", &["a.ts", "ghost.ts", "b.ts"]),
                ch("Again", &["a.ts"]),
                ch("UI", &["c.tsx"]),
            ],
            &paths,
        );
        let mut rest = ch("Everything else", &["d.md"]);
        rest.why = "Files the guide doesn't place.".to_string();
        assert_eq!(
            out,
            [ch("Core", &["a.ts", "b.ts"]), ch("UI", &["c.tsx"]), rest]
        );
    }
}
