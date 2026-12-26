//! What nit reads from and posts to GitHub, as the page reads it (`web/shared/server/github.ts`).

use nit_app::types::Side;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub head_sha: String,
}

pub type ThreadId = String;

/// A review thread already on the pull request. `line` is `None` for file-level or outdated
/// threads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: ThreadId,
    pub path: String,
    /// nit-app's, which the page has from wire.ts.
    #[cfg_attr(test, ts(type = "Side"))]
    pub side: Side,
    pub line: Option<u32>,
    pub start_line: Option<u32>,
    pub subject: ThreadSubject,
    pub resolved: bool,
    pub outdated: bool,
    pub comments: Vec<ThreadComment>,
}

/// Whether a thread is on lines or on the whole file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ThreadSubject {
    Line,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ThreadComment {
    pub id: String,
    pub author: String,
    pub avatar: Option<String>,
    pub body: String,
    pub created_at: String,
    pub url: String,
}

/// A CI check on the pull request's head commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Neutral,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub event: ReviewEvent,
    pub summary: String,
    pub comments: Vec<ReviewComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewEvent {
    Comment,
    Approve,
    RequestChanges,
}

/// One drafted comment. `id` is nit's, so the result can say which drafts were posted. `line`
/// is `None` for a file comment; `reply_to` answers an existing thread instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewComment {
    pub id: String,
    pub path: String,
    pub side: Side,
    pub line: Option<u32>,
    pub start_line: Option<u32>,
    pub body: String,
    pub reply_to: Option<ThreadId>,
}

/// What became of a review, or of one comment, sent to GitHub: the page's `PostResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Posted {
    pub url: Option<String>,
    pub posted: Vec<String>,
    /// Drafts posted as file comments because their lines are not in the pull request's diff.
    pub as_file_comments: Vec<String>,
    pub failed: Vec<PostFailure>,
    /// Drafts on lines nit couldn't check against the pull request's newest commit, and why: not
    /// sent, so still drafts. A line number from this checkout could be another line there.
    pub unchecked: Vec<PostFailure>,
    /// Why GitHub did not publish the review, when it took the comments and refused the
    /// verdict (approving your own pull request): they wait in your pending review there.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub submit_error: Option<String>,
}

/// A draft that wasn't posted, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct PostFailure {
    pub id: String,
    pub error: String,
}
