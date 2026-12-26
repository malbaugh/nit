//! A question about lines of the change: its instructions and prompt.

use nit_app::types::Side;

use crate::guidelines::{guidelines_block, Guidelines};
use crate::prompt::{attr, join, utf16_prefix, xml};

pub const ASK_INSTRUCTIONS: &str = r"You are a co-reviewer. The reviewer is reading the lines in <selection> and asks you about them.

Answer first, directly, in GitHub Markdown under 200 words: a few sentences or a short list.
Ground every claim: ask nit's tools (symbol for a name's definition, uses and callers; search for text), read the code (read, `path:start-end`), and cite it as path:line. Say plainly what you couldn't verify.
Make independent calls together in one turn; each extra turn keeps the reviewer waiting.
When the question touches the project's conventions, quote the rule in <guidelines> you rely on.
You read code here; editing and running commands are outside this tool.";

pub struct AskAt<'a> {
    pub question: &'a str,
    pub path: &'a str,
    pub side: Side,
    pub start: u32,
    pub end: u32,
    pub lines: &'a [String],
    pub file_diff: &'a str,
    pub guidelines: &'a Guidelines,
}

/// The ask prompt: the question, the lines, that file's diff, and the guidelines for it.
#[must_use]
pub fn ask_prompt(at: &AskAt<'_>) -> String {
    let place = if at.start == at.end {
        format!("line {}", at.start)
    } else {
        format!("lines {}-{}", at.start, at.end)
    };
    let side = if at.side == Side::Deletions {
        " (removed by this change)"
    } else {
        ""
    };
    let numbered: Vec<String> = at
        .lines
        .iter()
        .zip(at.start..)
        .map(|(l, n)| format!("{n}: {}", xml(l)))
        .collect();
    join(&[
        format!(
            "<selection file=\"{}\" at=\"{place}{side}\">\n{}\n</selection>",
            attr(at.path),
            numbered.join("\n")
        ),
        if at.file_diff.is_empty() {
            String::new()
        } else {
            format!(
                "<diff file=\"{}\">\n{}\n</diff>",
                attr(at.path),
                xml(utf16_prefix(at.file_diff, 40_000))
            )
        },
        guidelines_block(at.guidelines),
        format!("<question>\n{}\n</question>", xml(at.question.trim())),
    ])
}
