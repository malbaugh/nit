//! Comments your own agent leaves in a review (`nit mcp`'s `comment` tool): each becomes a draft on
//! the lines it names, held as AI's, as a co-review's findings are. Nothing is posted, and nothing
//! of it can be, until you accept it.

use std::future::Future;
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::place::{anchor, read_side, Sides, Spot};
use nit_app::types::{Draft, Place, Proposal, Severity, Side, Verdict};
use nit_code::patch::{hunk_ranges, Hunks};

/// `comment`'s input.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CommentIn {
    /// The comments to add, in one call.
    pub comments: Vec<Comment>,
}

/// One comment.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct Comment {
    /// "path:line" or "path:start-end", in the diff: lines of one hunk.
    pub at: String,
    /// What it says, in Markdown. nit's labels lead it: "blocking:", "question:", "nit:".
    pub body: String,
    /// true when the lines are of the file as it was before the change (removed lines).
    pub old: Option<bool>,
    /// Text to put in place of those lines, offered as a suggested change.
    pub suggestion: Option<String>,
    /// true to mark it important.
    pub important: Option<bool>,
}

/// The most comments one call adds.
const MOST: usize = 100;

/// What became of the comments: the drafts to save, and a line for each in the order given.
pub struct Placed {
    pub drafts: Vec<Draft>,
    pub said: Vec<String>,
}

/// Places `comments` on `patch`, read through the checkout at `root` and its `merge_base`.
pub async fn place(
    comments: &[Comment],
    patch: &str,
    existing: &[Draft],
    root: &Path,
    merge_base: &str,
) -> Placed {
    place_with(comments, patch, existing, |side, path| {
        read_side(root, merge_base, side, path)
    })
    .await
}

async fn place_with<F, Fut>(
    comments: &[Comment],
    patch: &str,
    existing: &[Draft],
    text: F,
) -> Placed
where
    F: Fn(Side, String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let files = hunk_ranges(patch);
    let sides = Sides::new(text);
    let mut placed = Placed {
        drafts: Vec::new(),
        said: Vec::new(),
    };
    for c in comments.iter().take(MOST) {
        let said = match draft(c, &files, &sides).await {
            Err(why) => format!("{}  not added: {why}", c.at),
            Ok(d) => {
                let same = |x: &Draft| {
                    (x.path.as_str(), x.side, x.end, x.body.trim())
                        == (d.path.as_str(), d.side, d.end, d.body.as_str())
                };
                if existing.iter().chain(&placed.drafts).any(same) {
                    format!("{}  already there", c.at)
                } else {
                    placed.drafts.push(d);
                    format!("{}  added", c.at)
                }
            }
        };
        placed.said.push(said);
    }
    if comments.len() > MOST {
        placed.said.push(format!(
            "{} more not added: {MOST} at most in a call",
            comments.len() - MOST
        ));
    }
    placed
}

/// One comment as a draft, or why it can't be one.
async fn draft<F, Fut>(
    c: &Comment,
    files: &[(String, Hunks)],
    sides: &Sides<F>,
) -> Result<Draft, String>
where
    F: Fn(Side, String) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    let body = c.body.trim();
    if body.is_empty() && c.suggestion.is_none() {
        return Err("it says nothing".into());
    }
    let (path, lines) = crate::place::place(&c.at);
    let Some((start, end)) = lines else {
        return Err("at names no line (path:line)".into());
    };
    let (start, end) = (start, end.unwrap_or(start));
    let side = if c.old == Some(true) {
        Side::Deletions
    } else {
        Side::Additions
    };
    if side == Side::Deletions && c.suggestion.is_some() {
        return Err("a suggestion can't replace removed lines".into());
    }
    let spot = Spot::on(files, side, &path).ok_or("not a file in this diff")?;
    let of_diff = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    if spot.hunk(of_diff(start), of_diff(end)).is_none() {
        let hunks: Vec<String> = spot.hunks.iter().map(|(a, b)| format!("{a}-{b}")).collect();
        return Err(if hunks.is_empty() {
            "no lines of the diff on that side".into()
        } else {
            format!("not lines of one hunk: {}", hunks.join(", "))
        });
    }
    let content = sides
        .read(side, spot.read)
        .await
        .ok_or("couldn't read the file")?;
    let (start, end) = (
        u32::try_from(start).unwrap_or(u32::MAX),
        u32::try_from(end).unwrap_or(u32::MAX),
    );
    let at = Place {
        path: spot.path.to_owned(),
        side,
        start,
        end,
    };
    let severity = if c.important == Some(true) {
        Severity::Important
    } else {
        Severity::Nit
    };
    let proposal = Proposal::new(Verdict::Confirmed, severity);
    Ok(Draft {
        suggestion: c.suggestion.clone(),
        ..Draft::proposed(at, anchor(&content, start, end), body.to_owned(), proposal)
    })
}

/// What `comment` answers.
#[must_use]
pub fn answered(placed: &Placed) -> String {
    let n = placed.drafts.len();
    let head = match n {
        0 => "No comments added.".to_owned(),
        1 => "1 comment added to the review in nit, waiting for the reviewer to accept it. Nothing is posted.".to_owned(),
        n => format!("{n} comments added to the review in nit, waiting for the reviewer to accept them. Nothing is posted."),
    };
    format!("{head}\n\n{}\n", placed.said.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/src/old.ts b/src/new.ts\nrename from src/old.ts\nrename to src/new.ts\n--- a/src/old.ts\n+++ b/src/new.ts\n@@ -2,2 +2,3 @@\n context\n-gone\n+one\n+two\n";

    fn comment(at: &str, body: &str) -> Comment {
        Comment {
            at: at.into(),
            body: body.into(),
            old: None,
            suggestion: None,
            important: None,
        }
    }

    async fn run(comments: &[Comment], existing: &[Draft]) -> Placed {
        place_with(comments, PATCH, existing, |side, path| async move {
            assert_eq!(
                path,
                if side == Side::Additions {
                    "src/new.ts"
                } else {
                    "src/old.ts"
                }
            );
            Some(
                if side == Side::Additions {
                    "first\ncontext\none\ntwo\nlast"
                } else {
                    "first\ncontext\ngone\nlast"
                }
                .to_owned(),
            )
        })
        .await
    }

    #[tokio::test]
    async fn a_comment_is_a_draft_on_its_lines_that_waits_to_be_accepted() {
        let important = Comment {
            important: Some(true),
            suggestion: Some("both".into()),
            ..comment("src/new.ts:3-4", "  blocking: merge these \n")
        };
        let placed = run(&[important], &[]).await;
        let d = &placed.drafts[0];
        assert_eq!(
            (d.path.as_str(), d.side, d.start, d.end),
            ("src/new.ts", Side::Additions, 3, 4)
        );
        assert_eq!(d.body, "blocking: merge these");
        assert_eq!(d.anchor, ["one", "two"]);
        assert_eq!(d.suggestion.as_deref(), Some("both"));
        let p = d.proposal.as_ref().unwrap();
        assert_eq!(p.severity, Severity::Important);
        assert!(!p.dismissed);
        assert_eq!(placed.said, ["src/new.ts:3-4  added"]);
    }

    /// A call's comments read each side of a file once, however many land on it: a removed
    /// line is a `git show`.
    #[tokio::test]
    async fn a_hundred_comments_on_a_file_read_each_side_once() {
        let reads = std::sync::Mutex::new(Vec::new());
        let comments: Vec<Comment> = (0..MOST)
            .map(|i| Comment {
                old: Some(i % 2 == 0),
                ..comment(
                    if i % 2 == 0 {
                        "src/old.ts:3"
                    } else {
                        "src/new.ts:3"
                    },
                    &format!("{i}"),
                )
            })
            .collect();
        let placed = place_with(&comments, PATCH, &[], |side, path| {
            reads.lock().unwrap().push((side, path));
            async { Some("first\ncontext\none\ntwo\nlast".to_owned()) }
        })
        .await;
        assert_eq!(placed.drafts.len(), MOST);
        assert_eq!(
            reads.into_inner().unwrap(),
            [
                (Side::Deletions, "src/old.ts".to_owned()),
                (Side::Additions, "src/new.ts".to_owned())
            ]
        );
    }

    #[tokio::test]
    async fn removed_lines_are_named_by_the_old_side_and_either_path() {
        let old = |at| Comment {
            old: Some(true),
            ..comment(at, "why?")
        };
        let placed = run(&[old("src/old.ts:3"), old("src/new.ts:2")], &[]).await;
        assert_eq!(placed.drafts.len(), 2);
        assert_eq!(placed.drafts[0].anchor, ["gone"]);
        assert_eq!(placed.drafts[0].path, "src/new.ts");
        assert_eq!(placed.drafts[0].side, Side::Deletions);
    }

    #[tokio::test]
    async fn one_that_cannot_be_a_comment_says_why_and_the_rest_are_added() {
        let placed = run(
            &[
                comment("src/new.ts:9", "outside"),
                comment("src/other.ts:1", "elsewhere"),
                comment("src/new.ts", "no line"),
                comment("src/new.ts:3", " "),
                comment("src/new.ts:4-3", "backwards"),
                comment("src/new.ts:0", "before the first"),
                Comment {
                    old: Some(true),
                    suggestion: Some("x".into()),
                    ..comment("src/new.ts:3", "s")
                },
                comment("src/new.ts:4", "here"),
            ],
            &[],
        )
        .await;
        assert_eq!(placed.drafts.len(), 1);
        assert_eq!(
            placed.said,
            [
                "src/new.ts:9  not added: not lines of one hunk: 2-4",
                "src/other.ts:1  not added: not a file in this diff",
                "src/new.ts  not added: at names no line (path:line)",
                "src/new.ts:3  not added: it says nothing",
                "src/new.ts:4-3  not added: not lines of one hunk: 2-4",
                "src/new.ts:0  not added: not lines of one hunk: 2-4",
                "src/new.ts:3  not added: a suggestion can't replace removed lines",
                "src/new.ts:4  added",
            ]
        );
    }

    #[tokio::test]
    async fn the_same_comment_twice_is_one() {
        let one = comment("src/new.ts:3", "why?");
        let first = run(&[one.clone(), one.clone()], &[]).await;
        assert_eq!(
            first.said,
            ["src/new.ts:3  added", "src/new.ts:3  already there"]
        );
        // Asked again later: it is there already, also once the reviewer accepted it.
        let mut kept = first.drafts;
        kept[0].proposal = None;
        assert_eq!(
            run(&[one], &kept).await.said,
            ["src/new.ts:3  already there"]
        );
    }
}
