//! What nit reads of GitHub: a pull request with its threads, checks and details, the pull
//! requests waiting for you, and the threads of merged ones.

use std::fmt::Write as _;
use std::path::Path;

use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::api::{probe, token, Api, ApiError, Login, TokenSource, NOT_SIGNED_IN};
use super::types::{Check, CheckState, PullRequest, Thread, ThreadComment, ThreadSubject};
use super::{api_for, NoApi, NoConnection, NO_ORIGIN};
use crate::git::Remote;
use nit_app::types::Side;

/// Your GitHub login for a host: the token saved in nit, else the GitHub CLI's.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct GitHubAccount {
    pub host: String,
    pub source: Option<TokenSource>,
    pub login: Option<String>,
    /// The token is the one saved in nit.
    pub saved: bool,
}

/// The GitHub account nit uses at `host`: where the token comes from and whose it is.
pub async fn account(host: &str) -> GitHubAccount {
    let a = probe(host).await;
    GitHubAccount {
        saved: a.source == Some(TokenSource::Nit),
        host: a.host,
        source: a.source,
        login: a.login,
    }
}

#[derive(Deserialize)]
pub(super) struct Found {
    items: Vec<Value>,
}

/// Open pull requests on `host` that ask for your review, most recently updated first: the
/// repository (`owner/name`), number, title, address and author of each.
pub(super) async fn waiting(host: &str, token: &str) -> Result<Vec<WaitingPullRequest>, ApiError> {
    let query = [
        ("q", "is:open is:pr review-requested:@me archived:false"),
        ("sort", "updated"),
        ("per_page", "30"),
    ];
    let found = Api::new(host, token)
        .get::<Found>("/search/issues", &query)
        .await?;
    Ok(found
        .items
        .iter()
        .map(|pr| {
            // .../repos/<owner>/<name>
            let repo = text(&pr["repository_url"]);
            let repo: Vec<&str> = repo.rsplitn(3, '/').take(2).collect();
            let repo = format!(
                "{}/{}",
                repo.get(1).unwrap_or(&""),
                repo.first().unwrap_or(&"")
            );
            WaitingPullRequest {
                repo,
                number: pr["number"].as_u64().unwrap_or_default(),
                title: text(&pr["title"]),
                url: text(&pr["html_url"]),
                author: text(&pr["user"]["login"]),
                updated_at: text(&pr["updated_at"]),
                draft: pr["draft"].as_bool().unwrap_or_default(),
                body: pr["body"].as_str().map(str::to_owned),
                your_review: None,
                clone: None,
                web: None,
                review: None,
            }
        })
        .collect())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// The pull requests on one host that wait for you.
pub struct ForYou {
    /// They ask for your review ([`waiting`]).
    pub requested: Vec<WaitingPullRequest>,
    /// You reviewed them and they changed since ([`changed_since_review`]).
    pub changed: Vec<WaitingPullRequest>,
}

/// The pull requests on `host` that wait for you; `None` when you aren't signed in.
///
/// # Errors
/// Why GitHub couldn't be asked, in its words.
pub async fn for_you(host: &str) -> Result<Option<ForYou>, String> {
    let Some(token) = token(host).await else {
        return Ok(None);
    };
    let (requested, changed) =
        tokio::try_join!(waiting(host, &token), changed_since_review(host, &token))
            // Without the address of GitHub's documentation, which says nothing more here.
            .map_err(|e| match e.to_string().split_once(" - http") {
                Some((why, _)) => why.to_owned(),
                None => e.to_string(),
            })?;
    Ok(Some(ForYou { requested, changed }))
}

pub(super) const REVIEWED_QUERY: &str =
    "query($q: String!) { search(query: $q, type: ISSUE, first: 30) { nodes {
          ... on PullRequest { number title url body isDraft updatedAt headRefOid author { login }
            repository { nameWithOwner } viewerLatestReview { state commit { oid } } }
        } } }";

/// Open pull requests on `host` that you reviewed and that changed since, most recently updated
/// first, as [`waiting`] lists its own with how you reviewed each (`yourReview`). Once you review,
/// GitHub drops the request, so [`waiting`] no longer has them.
pub(super) async fn changed_since_review(
    host: &str,
    token: &str,
) -> Result<Vec<WaitingPullRequest>, ApiError> {
    let q = "is:open is:pr reviewed-by:@me -author:@me archived:false sort:updated-desc";
    let found = Api::new(host, token)
        .graphql::<Value>(REVIEWED_QUERY, json!({ "q": q }))
        .await?;
    Ok(found["search"]["nodes"]
        .as_array()
        .map_or_default(|prs| prs.iter().filter_map(changed_since).collect()))
}

/// A pull request you reviewed, when its head is no longer the commit you reviewed. A reviewed
/// commit GitHub no longer has was pushed over, which is a change too.
pub(super) fn changed_since(pr: &Value) -> Option<WaitingPullRequest> {
    let review = &pr["viewerLatestReview"];
    if review.is_null() || review["commit"]["oid"] == pr["headRefOid"] {
        return None;
    }
    Some(WaitingPullRequest {
        repo: text(&pr["repository"]["nameWithOwner"]),
        number: pr["number"].as_u64().unwrap_or_default(),
        title: text(&pr["title"]),
        url: text(&pr["url"]),
        author: text(&pr["author"]["login"]),
        updated_at: text(&pr["updatedAt"]),
        draft: pr["isDraft"].as_bool().unwrap_or_default(),
        body: pr["body"].as_str().map(str::to_owned),
        your_review: Some(text(&review["state"])),
        clone: None,
        web: None,
        review: None,
    })
}

/// A pull request that waits for you, as the Launchpad lists it: GitHub's search and GraphQL name
/// the same facts differently.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct WaitingPullRequest {
    /// `owner/name`.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub updated_at: String,
    pub draft: bool,
    /// What its author wrote.
    pub body: Option<String>,
    /// On one you reviewed that changed since: how you did, as GitHub names a review's state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub your_review: Option<String>,
    /// A clone of its repository nit has reviewed in, where it can be opened: set by what knows
    /// the reviews.
    pub clone: Option<String>,
    /// Its repository's page on its host: set by what knows the host.
    pub web: Option<String>,
    /// The review already open for it.
    pub review: Option<String>,
}

pub(super) const PR_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) {
          viewer { login }
          repository(owner: $owner, name: $name) { pullRequest(number: $number) { id number title url state headRefOid } }
        }";

pub(super) const THREADS_QUERY: &str =
    "query($owner: String!, $name: String!, $number: Int!, $cursor: String) {
          repository(owner: $owner, name: $name) { pullRequest(number: $number) {
            reviewThreads(first: 100, after: $cursor) { pageInfo { hasNextPage endCursor } nodes {
  id isResolved isOutdated path line startLine diffSide subjectType
  comments(first: 100) { pageInfo { hasNextPage endCursor } nodes { id body createdAt url author { login avatarUrl } } } } }
          } }
        }";

/// A thread's comments past its first hundred.
pub(super) const COMMENTS_QUERY: &str = "query($id: ID!, $cursor: String) {
          node(id: $id) { ... on PullRequestReviewThread {
            comments(first: 100, after: $cursor) { pageInfo { hasNextPage endCursor } nodes {
              id body createdAt url author { login avatarUrl } } } } }
        }";

/// How many more pages of comments one thread is read to: a thousand more.
pub(super) const MORE_COMMENT_PAGES: usize = 10;

/// `mine` is the reader's own submitted reviews, the last one: a pending review is never among
/// them, so it can't stand in for the approval before it.
pub(super) const DETAILS_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!, $author: String!) {
        repository(owner: $owner, name: $name) { pullRequest(number: $number) {
          title state body headRefOid baseRefName isDraft createdAt author { login avatarUrl } reviewDecision
          mine: reviews(last: 1, author: $author, states: [APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED]) { nodes { state submittedAt url } }
          commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes {
            __typename
            ... on CheckRun { name status conclusion detailsUrl title
              annotations(first: 50) { nodes { path title message annotationLevel location { start { line } end { line } } } } }
            ... on StatusContext { context state targetUrl description }
          } } } } } }
        } }
      }";

pub(super) const PENDING_QUERY: &str =
    "query($owner: String!, $name: String!, $number: Int!, $author: String!) {
          repository(owner: $owner, name: $name) { pullRequest(number: $number) {
            reviews(first: 1, states: PENDING, author: $author) { nodes { id comments { totalCount } } }
          } }
        }";

pub(super) const ADD_REVIEW: &str = "mutation($pr: ID!, $commit: GitObjectID) { addPullRequestReview(input: { pullRequestId: $pr, commitOID: $commit }) { pullRequestReview { id } } }";
pub(super) const ADD_THREAD: &str = "mutation($input: AddPullRequestReviewThreadInput!) { addPullRequestReviewThread(input: $input) { thread { id } } }";
pub(super) const REPLY: &str = "mutation($review: ID!, $thread: ID!, $body: String!) { addPullRequestReviewThreadReply(input: { pullRequestReviewId: $review, pullRequestReviewThreadId: $thread, body: $body }) { comment { id } } }";
pub(super) const SUBMIT: &str = "mutation($review: ID!, $event: PullRequestReviewEvent!, $body: String) { submitPullRequestReview(input: { pullRequestReviewId: $review, event: $event, body: $body }) { pullRequestReview { url } } }";
pub(super) const RESOLVE: &str =
    "mutation($id: ID!) { resolveReviewThread(input: { threadId: $id }) { thread { id } } }";
pub(super) const UNRESOLVE: &str =
    "mutation($id: ID!) { unresolveReviewThread(input: { threadId: $id }) { thread { id } } }";

/// The pull request's files as you marked them, a hundred at a time.
pub(super) const MARKS_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!, $cursor: String) {
      repository(owner: $owner, name: $name) { pullRequest(number: $number) { headRefOid
        files(first: 100, after: $cursor) { pageInfo { hasNextPage endCursor } nodes { path viewerViewedState } }
      } }
    }";

/// A connection's `nodes`, any of which GraphQL may give as null.
#[derive(Deserialize)]
pub(super) struct Nodes<T> {
    nodes: Option<Vec<Option<T>>>,
}

impl<T> Nodes<T> {
    pub(super) fn all(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten().flatten()
    }
}

#[derive(Deserialize)]
pub(super) struct Repository<T> {
    pub(super) repository: PullOf<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PullOf<T> {
    pub(super) pull_request: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PrNode {
    id: String,
    number: u64,
    title: String,
    url: String,
    state: String,
    head_ref_oid: String,
}

#[derive(Deserialize)]
pub(super) struct Viewed {
    viewer: Login,
    repository: PullOf<PrNode>,
}

pub(super) fn vars(owner: &str, name: &str, number: u64) -> Value {
    json!({ "owner": owner, "name": name, "number": number })
}

/// The pull request for `branch`: `forced`, the one the user named, when its head is this
/// branch (or nit's `pr-<number>` for a fork's), else the branch's open one, else the one its
/// newest commit `at` went in with, merged or closed. A review is kept by folder, and a worktree
/// can move to another branch: the pull request it had is then not its.
pub(super) async fn find_pr(
    api: &Api,
    owner: &str,
    name: &str,
    branch: &str,
    at: &str,
    forced: Option<u64>,
) -> Result<Option<u64>, ApiError> {
    #[derive(Deserialize)]
    struct Numbered {
        number: u64,
    }
    #[derive(Deserialize)]
    struct Head {
        #[serde(rename = "ref")]
        name: String,
    }
    #[derive(Deserialize)]
    struct Headed {
        head: Head,
    }
    if let Some(number) = forced {
        let pr: Headed = api
            .get(&format!("/repos/{owner}/{name}/pulls/{number}"), &[])
            .await?;
        if pr.head.name == branch || branch == format!("pr-{number}") {
            return Ok(forced);
        }
    }
    let head = format!("{owner}:{branch}");
    let query = [
        ("head", head.as_str()),
        ("state", "open"),
        ("per_page", "1"),
    ];
    let open: Vec<Numbered> = api
        .get(&format!("/repos/{owner}/{name}/pulls"), &query)
        .await?;
    if let Some(open) = open.first() {
        return Ok(Some(open.number));
    }
    past_pr(api, owner, name, branch, at).await
}

/// The latest pull request from `branch`, not a fork's of that name, that has the commit `at`.
/// By the commit, not the branch's name alone: a name is used again, and commits made after a
/// merge are new work that no pull request has.
pub(super) async fn past_pr(
    api: &Api,
    owner: &str,
    name: &str,
    branch: &str,
    at: &str,
) -> Result<Option<u64>, ApiError> {
    #[derive(Deserialize)]
    struct Labelled {
        label: String,
    }
    #[derive(Deserialize)]
    struct Past {
        number: u64,
        head: Labelled,
    }
    if at.is_empty() {
        return Ok(None);
    }
    let url = format!("/repos/{owner}/{name}/commits/{at}/pulls");
    let past: Vec<Past> = match api.get(&url, &[]).await {
        Ok(past) => past,
        // GitHub doesn't have the commit: it was never pushed.
        Err(ApiError::Http {
            status: 404 | 422, ..
        }) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(past
        .into_iter()
        // "owner:branch"; a remote can spell the owner in other capitals than GitHub does.
        .filter(|p| {
            p.head
                .label
                .split_once(':')
                .is_some_and(|(from, of)| from.eq_ignore_ascii_case(owner) && of == branch)
        })
        .map(|p| p.number)
        .max())
}

/// The viewer's login, the pull request's node id, and the pull request.
pub(super) async fn pull_request(
    api: &Api,
    owner: &str,
    name: &str,
    number: u64,
) -> Result<(String, String, PullRequest), ApiError> {
    let r: Viewed = api.graphql(PR_QUERY, vars(owner, name, number)).await?;
    let p = r.repository.pull_request;
    let pr = PullRequest {
        number: p.number,
        title: p.title,
        url: p.url,
        state: p.state,
        head_sha: p.head_ref_oid,
    };
    Ok((r.viewer.login, p.id, pr))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Author {
    login: String,
    avatar_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommentNode {
    id: String,
    body: String,
    created_at: String,
    url: String,
    author: Option<Author>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ThreadNode {
    id: String,
    is_resolved: bool,
    is_outdated: bool,
    path: String,
    line: Option<u32>,
    start_line: Option<u32>,
    diff_side: String,
    subject_type: String,
    comments: CommentConnection,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommentConnection {
    #[serde(default)]
    page_info: Option<PageInfo>,
    #[serde(flatten)]
    nodes: Nodes<CommentNode>,
}

impl CommentConnection {
    fn next(&mut self) -> Option<String> {
        let page = self.page_info.take().filter(|p| p.has_next_page)?;
        page.end_cursor
    }
}

#[derive(Deserialize)]
pub(super) struct CommentsOf {
    comments: CommentConnection,
}

#[derive(Deserialize)]
pub(super) struct NodeOf {
    node: Option<CommentsOf>,
}

/// Reads the rest of `t`'s comments, past the first page, up to [`MORE_COMMENT_PAGES`] more. A
/// page that can't be read ends it: the thread keeps the comments it has.
pub(super) async fn more_comments(api: &Api, t: &mut ThreadNode) {
    let mut cursor = t.comments.next();
    for _ in 0..MORE_COMMENT_PAGES {
        let Some(after) = cursor else { return };
        let vars = json!({ "id": t.id, "cursor": after });
        let Ok(NodeOf {
            node: Some(mut more),
        }) = api.graphql_partial(COMMENTS_QUERY, vars).await
        else {
            return;
        };
        cursor = more.comments.next();
        let nodes = more.comments.nodes.nodes.into_iter().flatten();
        t.comments.nodes.nodes.get_or_insert_default().extend(nodes);
    }
}

pub(super) fn to_thread(t: ThreadNode) -> Thread {
    Thread {
        id: t.id,
        path: t.path,
        side: if t.diff_side == "LEFT" {
            Side::Deletions
        } else {
            Side::Additions
        },
        line: t.line,
        start_line: t.start_line,
        subject: if t.subject_type == "FILE" {
            ThreadSubject::File
        } else {
            ThreadSubject::Line
        },
        resolved: t.is_resolved,
        outdated: t.is_outdated,
        comments: t
            .comments
            .nodes
            .all()
            .map(|c| ThreadComment {
                id: c.id,
                author: c
                    .author
                    .as_ref()
                    .map_or_else(|| "ghost".to_owned(), |a| a.login.clone()),
                avatar: c.author.map(|a| a.avatar_url),
                body: c.body,
                created_at: c.created_at,
                url: c.url,
            })
            .collect(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PageInfo {
    pub(super) has_next_page: bool,
    pub(super) end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ThreadsPage {
    review_threads: ThreadConnection,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ThreadConnection {
    page_info: PageInfo,
    #[serde(flatten)]
    nodes: Nodes<ThreadNode>,
}

pub(super) async fn fetch_threads(
    api: &Api,
    owner: &str,
    name: &str,
    number: u64,
) -> Result<Vec<Thread>, ApiError> {
    let mut threads = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut v = vars(owner, name, number);
        v["cursor"] = json!(cursor);
        let r: Repository<ThreadsPage> = api.graphql_partial(THREADS_QUERY, v).await?;
        let page = r.repository.pull_request.review_threads;
        for mut t in page.nodes.all() {
            more_comments(api, &mut t).await;
            threads.push(to_thread(t));
        }
        cursor = page
            .page_info
            .end_cursor
            .filter(|_| page.page_info.has_next_page);
        if cursor.is_none() {
            return Ok(threads);
        }
    }
}

pub(super) const MERGED_QUERY: &str =
    "query($q: String!, $first: Int!) { search(query: $q, type: ISSUE, first: $first) { nodes {
      ... on PullRequest { number title url } } } }";

/// How many merged pull requests' threads are read at once.
pub(super) const MERGED_AT_ONCE: usize = 6;

/// A merged pull request and its review threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub threads: Vec<Thread>,
}

#[derive(Deserialize)]
pub(super) struct MergedRef {
    number: u64,
    title: String,
    url: String,
}

#[derive(Deserialize)]
pub(super) struct MergedSearch {
    search: Nodes<MergedRef>,
}

/// The `most` most recently updated pull requests merged in `root`'s GitHub repository, with
/// their review threads, most recent first. `before` (`YYYY-MM-DD`) keeps only those merged
/// earlier.
///
/// # Errors
/// Why GitHub couldn't be asked: the repository isn't on GitHub, you aren't signed in, or
/// GitHub's own words.
pub async fn merged_threads(
    root: &Path,
    most: usize,
    before: Option<&str>,
) -> Result<Vec<Merged>, NoConnection> {
    let (repo, api) = api_for(root).await.map_err(|why| match why {
        NoApi::NoOrigin => NoConnection::Other(NO_ORIGIN.into()),
        NoApi::Elsewhere { host, .. } => NoConnection::Other(format!(
            "{host} isn't GitHub: nit reads past reviews from GitHub only."
        )),
        NoApi::SignedOut => NoConnection::SignedOut(format!(
            "{NOT_SIGNED_IN} Sign in (`gh auth login`, or a token in Settings → GitHub) to read past reviews."
        )),
    })?;
    merged_from(&api, &repo, most, before)
        .await
        .map_err(|e| NoConnection::Other(e.to_string()))
}

pub(super) async fn merged_from(
    api: &Api,
    repo: &Remote,
    most: usize,
    before: Option<&str>,
) -> Result<Vec<Merged>, ApiError> {
    let mut q = format!(
        "repo:{}/{} is:pr is:merged sort:updated-desc",
        repo.owner, repo.name
    );
    if let Some(day) = before {
        let _ = write!(q, " merged:<{day}");
    }
    let found: MergedSearch = api
        .graphql_partial(MERGED_QUERY, json!({ "q": q, "first": most.min(100) }))
        .await?;
    stream::iter(found.search.all())
        .map(|pr| async move {
            let threads = fetch_threads(api, &repo.owner, &repo.name, pr.number).await?;
            Ok(Merged {
                number: pr.number,
                title: pr.title,
                url: pr.url,
                threads,
            })
        })
        .buffered(MERGED_AT_ONCE)
        .collect::<Vec<Result<Merged, ApiError>>>()
        .await
        .into_iter()
        .collect()
}

#[derive(Deserialize)]
pub(super) struct Line {
    line: u32,
}

#[derive(Deserialize)]
pub(super) struct Location {
    start: Line,
    end: Line,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AnnotationNode {
    path: String,
    title: Option<String>,
    message: String,
    annotation_level: String,
    location: Location,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
pub(super) enum Context {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        name: String,
        status: String,
        conclusion: Option<String>,
        details_url: Option<String>,
        title: Option<String>,
        annotations: Nodes<AnnotationNode>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        context: String,
        state: String,
        target_url: Option<String>,
        description: Option<String>,
    },
}

#[derive(Deserialize)]
pub(super) struct Rollup {
    contexts: Nodes<Context>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Commit {
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
pub(super) struct CommitNode {
    commit: Commit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DetailsNode {
    title: String,
    state: String,
    body: String,
    head_ref_oid: String,
    #[serde(default)]
    base_ref_name: Option<String>,
    is_draft: bool,
    created_at: String,
    author: Option<Author>,
    commits: Nodes<CommitNode>,
    #[serde(default)]
    review_decision: Option<String>,
    /// The reader's own last submitted review. Asked for by author and by state, so a review
    /// still pending (GitHub's page has one open, or a post it wouldn't submit) doesn't hide it.
    #[serde(default)]
    mine: Option<Nodes<ReviewNode>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReviewNode {
    state: String,
    submitted_at: Option<String>,
    url: String,
}

/// The reader's last submitted review, as the page's `MyReview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MyReview {
    #[cfg_attr(
        test,
        ts(type = "\"APPROVED\" | \"CHANGES_REQUESTED\" | \"COMMENTED\" | \"DISMISSED\"")
    )]
    state: String,
    /// Milliseconds since 1970.
    at: Option<i64>,
    url: String,
}

/// A line a check flagged, as the page's `CheckAnnotation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "CheckAnnotation"))]
pub struct Annotation {
    id: String,
    check: String,
    path: String,
    start: u32,
    end: u32,
    level: AnnotationLevel,
    title: Option<String>,
    message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum AnnotationLevel {
    Failure,
    Warning,
    Notice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Person {
    pub login: String,
    pub avatar: String,
}

/// What changes while you review: the title and description, the head commit and its checks.
#[derive(Debug)]
pub(super) struct Details {
    pub(super) title: String,
    pub(super) state: String,
    pub(super) head_sha: String,
    pub(super) base: Option<String>,
    pub(super) body: String,
    pub(super) author: Option<Person>,
    pub(super) draft: bool,
    /// Milliseconds since 1970, `None` where `Date.parse` gave `NaN`.
    pub(super) opened_at: Option<i64>,
    pub(super) checks: Vec<Check>,
    pub(super) annotations: Vec<Annotation>,
    /// `APPROVED`, `CHANGES_REQUESTED` or `REVIEW_REQUIRED`, where the branch's rules ask for reviews.
    pub(super) decision: Option<String>,
    pub(super) my_review: Option<MyReview>,
}

pub(super) const FAILED: [&str; 5] = [
    "FAILURE",
    "TIMED_OUT",
    "ACTION_REQUIRED",
    "STARTUP_FAILURE",
    "ERROR",
];

pub(super) fn my_review(nodes: Option<Nodes<ReviewNode>>) -> Option<MyReview> {
    nodes
        .into_iter()
        .flat_map(Nodes::all)
        .last()
        .map(|r| MyReview {
            state: r.state,
            at: r.submitted_at.as_deref().and_then(parse_time),
            url: r.url,
        })
}

pub(super) fn to_details(p: DetailsNode) -> Details {
    let mut checks = Vec::new();
    let mut annotations = Vec::new();
    let contexts = p
        .commits
        .all()
        .next()
        .and_then(|c| c.commit.status_check_rollup);
    for n in contexts.into_iter().flat_map(|r| r.contexts.all()) {
        match n {
            Context::StatusContext {
                context,
                state,
                target_url,
                description,
            } => {
                let state = match state.as_str() {
                    "SUCCESS" => CheckState::Success,
                    s if FAILED.contains(&s) => CheckState::Failure,
                    _ => CheckState::Pending,
                };
                checks.push(Check {
                    name: context,
                    state,
                    url: target_url,
                    summary: description,
                });
            }
            Context::CheckRun {
                name,
                status,
                conclusion,
                details_url,
                title,
                annotations: found,
            } => {
                let state = match conclusion.as_deref() {
                    _ if status != "COMPLETED" => CheckState::Pending,
                    Some("SUCCESS") => CheckState::Success,
                    Some(c) if FAILED.contains(&c) => CheckState::Failure,
                    _ => CheckState::Neutral,
                };
                for (i, a) in found.all().enumerate() {
                    annotations.push(Annotation {
                        id: format!("{name}:{i}"),
                        check: name.clone(),
                        path: a.path,
                        start: a.location.start.line,
                        end: a.location.end.line,
                        level: match a.annotation_level.as_str() {
                            "FAILURE" => AnnotationLevel::Failure,
                            "WARNING" => AnnotationLevel::Warning,
                            _ => AnnotationLevel::Notice,
                        },
                        title: a.title,
                        message: a.message,
                    });
                }
                checks.push(Check {
                    name,
                    state,
                    url: details_url,
                    summary: title,
                });
            }
        }
    }
    // Failures first, then what's still running, as GitHub lists them.
    let rank = |s: CheckState| match s {
        CheckState::Failure => 0,
        CheckState::Pending => 1,
        CheckState::Neutral => 2,
        CheckState::Success => 3,
    };
    checks.sort_by(|a, b| {
        rank(a.state)
            .cmp(&rank(b.state))
            .then_with(|| locale_compare(&a.name, &b.name))
    });
    Details {
        title: p.title,
        state: p.state,
        head_sha: p.head_ref_oid,
        base: p.base_ref_name,
        body: p.body,
        author: p.author.map(|a| Person {
            login: a.login,
            avatar: a.avatar_url,
        }),
        draft: p.is_draft,
        opened_at: parse_time(&p.created_at),
        checks,
        annotations,
        decision: p.review_decision,
        my_review: my_review(p.mine),
    }
}

/// Milliseconds since 1970 for GitHub's `2026-11-01T00:00:00Z`.
pub(super) fn parse_time(text: &str) -> Option<i64> {
    let mut shape = text.bytes().zip("0000-00-00T00:00:00Z".bytes());
    if text.len() != 20
        || !shape.all(|(got, want)| {
            if want == b'0' {
                got.is_ascii_digit()
            } else {
                got == want
            }
        })
    {
        return None;
    }
    let num = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, minute, second) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100
        + day_of_year
        - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000)
}

pub(super) async fn fetch_details(
    api: &Api,
    owner: &str,
    name: &str,
    number: u64,
    viewer: &str,
) -> Result<Details, ApiError> {
    let mut v = vars(owner, name, number);
    v["author"] = json!(viewer);
    let r: Repository<DetailsNode> = api.graphql_partial(DETAILS_QUERY, v).await?;
    Ok(to_details(r.repository.pull_request))
}

/// `a.localeCompare(b)`, as the Bun server sorted check names: JavaScript's default is ICU's root
/// collation, and this is the same collation.
pub(super) fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    use icu_collator::{options::CollatorOptions, Collator, CollatorBorrowed, CollatorPreferences};
    static ROOT: std::sync::LazyLock<Option<CollatorBorrowed<'static>>> =
        std::sync::LazyLock::new(|| {
            Collator::try_new(CollatorPreferences::default(), CollatorOptions::default()).ok()
        });
    // The collation data is compiled in, so there is always one; plain order is only a fallback.
    ROOT.as_ref()
        .map_or_else(|| a.cmp(b), |root| root.compare(a, b))
}
