//! What nit writes to GitHub: comments placed at their lines on the pull request and posted as
//! one review, and your viewed marks.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};

use super::api::ApiError;
use super::read::{
    Nodes, PageInfo, Repository, ADD_REVIEW, ADD_THREAD, MARKS_QUERY, PENDING_QUERY, REPLY, SUBMIT,
};
use super::types::{PostFailure, Posted, Review, ReviewComment, ReviewEvent, Thread};
use super::Ctx;
use crate::fetch::Origin;
use crate::git;
use nit_app::types::{Draft, Side};

/// What GitHub says of one file of the pull request, for you.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mark {
    Viewed,
    Unviewed,
    /// Viewed, and changed since.
    Dismissed,
}

/// The pull request's files as you marked them on GitHub, at its commit `head`.
#[derive(Debug, Clone)]
pub struct Marks {
    /// The pull request's node id, and whose marks these are.
    pub pr: String,
    pub viewer: String,
    pub head: String,
    /// Where its own diff starts in this checkout; none when its base was never fetched.
    pub merge_base: Option<String>,
    pub files: BTreeMap<String, Mark>,
}

/// GitHub didn't give your viewed marks, or didn't take some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarksError {
    pub message: String,
    /// GitHub answered and refused, as it does a token without the access: the same the next time.
    /// Otherwise it wasn't reached, or asked nit to slow down.
    pub refused: bool,
}

impl MarksError {
    pub(super) fn moved() -> Self {
        Self {
            message: "the pull request couldn't be read".into(),
            refused: false,
        }
    }
}

impl From<ApiError> for MarksError {
    fn from(e: ApiError) -> Self {
        let refused = match &e {
            ApiError::Http { status, message } => {
                matches!(status, 401 | 403 | 404) && !message.contains("rate limit")
            }
            ApiError::Graphql(message) => !message.contains("rate limit"),
            ApiError::Shape(_) | ApiError::Refused(_) => false,
        };
        // A call's mutations each fail alike: what the first said.
        let message = e.to_string();
        let first = message.split("; ").next();
        Self {
            message: first.unwrap_or(&message).to_owned(),
            refused,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MarksPage {
    head_ref_oid: String,
    files: Option<FileConnection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FileConnection {
    page_info: PageInfo,
    #[serde(flatten)]
    nodes: Nodes<FileNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FileNode {
    path: String,
    viewer_viewed_state: Mark,
}

/// The pull request's head commit and how you marked each of its files. A push while the pages
/// are read is an error: the pages would be of two versions.
pub(super) async fn fetch_marks(c: &Ctx) -> Result<(String, BTreeMap<String, Mark>), ApiError> {
    let mut files = BTreeMap::new();
    let mut head: Option<String> = None;
    let mut cursor: Option<String> = None;
    loop {
        let mut v = c.vars();
        v["cursor"] = json!(cursor);
        // Writes are decided on it, so an answer with a part missing is no answer.
        let r: Repository<MarksPage> = c.api.graphql(MARKS_QUERY, v).await?;
        let page = r.repository.pull_request;
        if head.as_ref().is_some_and(|h| *h != page.head_ref_oid) {
            return Err(ApiError::Refused("the pull request moved on".into()));
        }
        head = Some(page.head_ref_oid.clone());
        let next = page.files.and_then(|f| {
            files.extend(f.nodes.all().map(|n| (n.path, n.viewer_viewed_state)));
            f.page_info.end_cursor.filter(|_| f.page_info.has_next_page)
        });
        // The same cursor again would be read for ever.
        if next.is_none() || next == cursor {
            return Ok((page.head_ref_oid, files));
        }
        cursor = next;
    }
}

/// The most files marked in one call.
pub const MARKS_AT_ONCE: usize = 40;

/// Marks `paths` viewed or not, for you: one call with a mutation for each.
pub(super) async fn send_marks(c: &Ctx, paths: &[String], viewed: bool) -> Result<(), ApiError> {
    let field = if viewed {
        "markFileAsViewed"
    } else {
        "unmarkFileAsViewed"
    };
    let mut takes = String::from("$pr: ID!");
    let mut marks = String::new();
    let mut v = json!({ "pr": c.id });
    for (i, path) in paths.iter().enumerate() {
        let _ = write!(takes, ", $p{i}: String!");
        let _ = write!(
            marks,
            " m{i}: {field}(input: {{ pullRequestId: $pr, path: $p{i} }}) {{ clientMutationId }}"
        );
        v[format!("p{i}")] = json!(path);
    }
    c.api
        .graphql::<Value>(&format!("mutation({takes}) {{{marks} }}"), v)
        .await
        .map(|_| ())
}

/// How long the pull request's newest commit may take to fetch, to place its threads.
pub(super) const FETCH_HEAD_WITHIN: Duration = Duration::from_secs(10);

/// What changed in this checkout since the pull request's newest commit, file by file. GitHub
/// numbers a thread's lines as that commit has them; a checkout behind it, ahead of it or with
/// edits of its own has them elsewhere, and a thread would show beside another line, or a
/// comment posted from here land on one.
pub(super) struct SinceHead<'a> {
    root: &'a Path,
    head: &'a str,
    /// The files whose working copy isn't the commit's.
    unlike: HashSet<String>,
    files: BTreeMap<String, Option<git::Changes>>,
}

impl<'a> SinceHead<'a> {
    /// `None` when the commit can't be had: nothing can be moved then. It is fetched from `origin`
    /// first when this clone hasn't it (a push since the checkout).
    async fn of(root: &'a Path, number: u64, head: &'a str, origin: &Origin) -> Option<Self> {
        if !git::exists(root, head).await {
            let from = crate::fetch::github_head(number);
            crate::fetch::fetch_next_within(root, origin, &from, number, FETCH_HEAD_WITHIN).await;
        }
        let unlike = git::unlike(root, head).await?;
        Some(Self {
            root,
            head,
            unlike,
            files: BTreeMap::new(),
        })
    }

    /// Where something at lines `start` to `line` of `path` is now: `step` follows a line through
    /// the file's change since the commit, one way or the other ([`git::follow_line`],
    /// [`git::line_before`]).
    async fn place(
        &mut self,
        path: &str,
        start: Option<u32>,
        line: u32,
        step: fn(u32, &git::Changes) -> Option<u32>,
    ) -> Place {
        let Some(changed) = self.changes(path).await else {
            return Place::Unchanged;
        };
        let start = start.map(|l| step(l, changed));
        match (step(line, changed), start) {
            (Some(line), None) => Place::At { start: None, line },
            (Some(line), Some(Some(start))) => Place::At {
                start: Some(start),
                line,
            },
            _ => Place::Gone,
        }
    }

    /// How `path` changed since the commit; `None` when it didn't, or can't be told.
    async fn changes(&mut self, path: &str) -> Option<&git::Changes> {
        if !self.unlike.contains(path) {
            return None;
        }
        if !self.files.contains_key(path) {
            let found = git::changes_since(self.root, self.head, path).await;
            self.files.insert(path.to_owned(), found);
        }
        self.files.get(path)?.as_ref()
    }
}

/// Where a thread or comment is, after the change to its file since the commit.
enum Place {
    /// Its file didn't change, or the change can't be told: where it was.
    Unchanged,
    At {
        start: Option<u32>,
        line: u32,
    },
    /// One of its own lines changed.
    Gone,
}

/// "Line N" or "Lines a–b", for a comment that names its lines.
fn lines_label(start: Option<u32>, line: u32) -> String {
    start.map_or_else(|| format!("Line {line}"), |s| format!("Lines {s}–{line}"))
}

/// The threads at their lines in this checkout. One whose own lines changed here can't be
/// placed, and shows as outdated.
pub(super) async fn placed_here(
    root: &Path,
    origin: &Origin,
    number: u64,
    head: &str,
    mut threads: Vec<Thread>,
) -> Vec<Thread> {
    let Some(mut since) = SinceHead::of(root, number, head, origin).await else {
        return threads; // as GitHub has them
    };
    for t in &mut threads {
        if t.side != Side::Additions {
            continue;
        }
        let Some(line) = t.line else {
            continue;
        };
        match since
            .place(&t.path, t.start_line, line, git::follow_line)
            .await
        {
            Place::Unchanged => {}
            Place::At { start, line } => {
                t.line = Some(line);
                t.start_line = start;
            }
            Place::Gone => {
                t.line = None;
                t.start_line = None;
                t.outdated = true;
            }
        }
    }
    threads
}

/// The comments at their lines in the pull request's newest commit, as GitHub numbers them. One
/// on a line of this checkout's own (an edit not pushed) isn't on GitHub: it goes on the file,
/// naming its line here, and is listed with the ids returned.
pub(super) async fn placed_there(
    root: &Path,
    origin: &Origin,
    number: u64,
    head: &str,
    mut review: Review,
) -> (Review, Vec<String>) {
    let mut on_file = Vec::new();
    let Some(mut since) = SinceHead::of(root, number, head, origin).await else {
        return (review, on_file);
    };
    for d in &mut review.comments {
        if d.reply_to.is_some() || d.side != Side::Additions {
            continue;
        }
        let Some(line) = d.line else {
            continue;
        };
        match since
            .place(&d.path, d.start_line, line, git::line_before)
            .await
        {
            Place::Unchanged => {}
            Place::At { start, line } => {
                d.line = Some(line);
                d.start_line = start;
            }
            Place::Gone => {
                let at = lines_label(d.start_line, line);
                d.body = format!("**{at}:** {}", d.body);
                d.line = None;
                d.start_line = None;
                on_file.push(d.id.clone());
            }
        }
    }
    (review, on_file)
}

/// A line GitHub can't place in the pull request's diff, as opposed to a network or permission error.
pub(super) static UNPLACED: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\bline\b|diff|resolve").unwrap_or_else(|_| unreachable!())
});

/// Posts one comment into the pending review; true when it went up as a file comment instead.
pub(super) async fn add_comment(
    c: &Ctx,
    review: &str,
    d: &ReviewComment,
) -> Result<bool, ApiError> {
    let add_thread = |input: Value| {
        c.api
            .graphql::<Value>(ADD_THREAD, json!({ "input": input }))
    };
    if let Some(thread) = &d.reply_to {
        c.api
            .graphql::<Value>(
                REPLY,
                json!({ "review": review, "thread": thread, "body": d.body }),
            )
            .await?;
        return Ok(false);
    }
    let Some(line) = d.line else {
        add_thread(json!({ "pullRequestReviewId": review, "path": d.path, "body": d.body, "subjectType": "FILE" }))
            .await?;
        return Ok(false);
    };
    let side = if d.side == Side::Deletions {
        "LEFT"
    } else {
        "RIGHT"
    };
    let mut input = json!({
        "pullRequestReviewId": review, "path": d.path, "body": d.body, "line": line, "side": side, "subjectType": "LINE",
    });
    if let Some(start) = d.start_line {
        input["startLine"] = json!(start);
        input["startSide"] = json!(side);
    }
    match add_thread(input).await {
        Ok(_) => Ok(false),
        Err(e) if UNPLACED.is_match(&e.to_string()) => {
            let at = lines_label(d.start_line, line);
            let removed = if d.side == Side::Deletions {
                " (removed)"
            } else {
                ""
            };
            let body = format!("**{at}{removed}:** {}", d.body);
            add_thread(json!({ "pullRequestReviewId": review, "path": d.path, "body": body, "subjectType": "FILE" }))
                .await?;
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

/// `result` with the comments `placed_there` put on their file that GitHub took listed as such.
pub(super) fn with_file_comments(mut result: Posted, on_file: &[String]) -> Posted {
    for id in on_file {
        if result.posted.contains(id) && !result.as_file_comments.contains(id) {
            result.as_file_comments.push(id.clone());
        }
    }
    result
}

/// Posts a review: a pending review (reused if one exists), one thread or reply per comment,
/// then submit with the verdict. A line GitHub won't accept (outside the PR's diff) is retried
/// as a file comment that names the line. Only what GitHub confirmed counts as posted.
///
/// A comment GitHub took is posted even when it then refuses the verdict (approving your own
/// pull request): it is in the pending review, and `submit_error` says why that wasn't
/// published. Posting again submits that pending review; nothing is added to it twice.
///
/// `single` posts one comment at once, as GitHub's "Add single comment" does. It refuses when you
/// already have a pending review there with comments in it: submitting would publish them too.
pub(super) async fn post(c: &Ctx, review: &Review, single: bool) -> Result<Posted, ApiError> {
    let mut v = c.vars();
    v["author"] = json!(c.viewer);
    let existing: Value = c.api.graphql(PENDING_QUERY, v).await?;
    let pending = existing
        .pointer("/repository/pullRequest/reviews/nodes/0/id")
        .and_then(Value::as_str);
    // Comments already waiting in it, from GitHub's own page or a post it wouldn't submit.
    let waiting = existing
        .pointer("/repository/pullRequest/reviews/nodes/0/comments/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if single && waiting > 0 {
        let comments = if waiting == 1 { "comment" } else { "comments" };
        return Err(ApiError::Refused(format!(
            "You have a pending review on GitHub with {waiting} {comments}, and posting this one alone would publish them too. Add it to your review and submit them together."
        )));
    }
    let review_id = if let Some(id) = pending {
        id.to_owned()
    } else {
        let added: Value = c.api.graphql(ADD_REVIEW, json!({ "pr": c.id })).await?;
        added
            .pointer("/addPullRequestReview/pullRequestReview/id")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::Refused("GitHub didn't start a review".into()))?
            .to_owned()
    };
    // The futures are made up front: built inside the stream's closure they aren't provably
    // Send, which the server needs.
    let review_id = review_id.as_str();
    let tasks: Vec<_> = review
        .comments
        .iter()
        .map(|d| async move { (d.id.as_str(), add_comment(c, review_id, d).await) })
        .collect();
    let outcomes: Vec<(&str, Result<bool, ApiError>)> =
        stream::iter(tasks).buffer_unordered(4).collect().await;
    let mut result = Posted {
        url: None,
        posted: Vec::new(),
        as_file_comments: Vec::new(),
        failed: Vec::new(),
        submit_error: None,
    };
    for (id, outcome) in outcomes {
        match outcome {
            Ok(as_file) => {
                if as_file {
                    result.as_file_comments.push(id.to_owned());
                }
                result.posted.push(id.to_owned());
            }
            Err(e) => result.failed.push(PostFailure {
                id: id.to_owned(),
                error: e.to_string(),
            }),
        }
    }
    // Submit even if some comments failed: what was added is real; failed drafts stay local.
    let summary = review.summary.trim();
    let anything = !result.posted.is_empty() || waiting > 0 || !summary.is_empty();
    if anything || review.event != ReviewEvent::Comment {
        let body = (!summary.is_empty()).then_some(summary);
        let submitted = c
            .api
            .graphql::<Value>(
                SUBMIT,
                json!({ "review": review_id, "event": review.event, "body": body }),
            )
            .await;
        match submitted {
            Ok(submitted) => {
                result.url = submitted
                    .pointer("/submitPullRequestReview/pullRequestReview/url")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            // The comments are up, in the pending review: an error here would leave them
            // drafts as well, and the next post would add each a second time.
            Err(e) => result.submit_error = Some(e.to_string()),
        }
    }
    Ok(result)
}

/// The fence for a block that holds `text`: backticks, three at least and one more than the
/// longest run of them in the text, so nothing in it closes the block early.
pub(super) fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// A draft as GitHub takes it: a suggestion becomes a suggestion block in the body.
pub(super) fn comment_of(d: &Draft) -> ReviewComment {
    let body = match &d.suggestion {
        None => d.body.clone(),
        Some(s) => {
            let fence = fence(s);
            format!("{}\n\n{fence}suggestion\n{s}\n{fence}", d.body.trim())
                .trim()
                .to_owned()
        }
    };
    ReviewComment {
        id: d.id.clone(),
        path: d.path.clone(),
        side: d.side,
        line: (d.start != 0).then_some(d.end),
        start_line: (d.start != 0 && d.start != d.end).then_some(d.start),
        body,
        reply_to: d.reply_to.clone().filter(|r| !r.is_empty()),
    }
}
