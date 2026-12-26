// Written by `cargo test -p nit-repo github_ts` from crates/nit-repo/src/github: change the Rust, never this file.
import type { Side } from "./wire";

export type AnnotationLevel = "failure" | "warning" | "notice";

/**
 * A CI check on the pull request's head commit.
 */
export type Check = {
  name: string;
  state: CheckState;
  url: string | null;
  summary: string | null;
};

/**
 * A line a check flagged, as the page's `CheckAnnotation`.
 */
export type CheckAnnotation = {
  id: string;
  check: string;
  path: string;
  start: number;
  end: number;
  level: AnnotationLevel;
  title: string | null;
  message: string;
};

export type CheckState = "success" | "failure" | "pending" | "neutral";

/**
 * Your GitHub login for a host: the token saved in nit, else the GitHub CLI's.
 */
export type GitHubAccount = {
  host: string;
  source: TokenSource | null;
  login: string | null;
  /**
   * The token is the one saved in nit.
   */
  saved: boolean;
};

/**
 * What nit knows of the pull request, as the page reads it (`GitHubState`).
 */
export type GitHubState =
  | { "status": "ready" } & Ready
  | { "status": "unavailable" } & GitHubUnavailable;

/**
 * Why there is no pull request to show, as the page reads it.
 */
export type GitHubUnavailable = {
  reason: string;
  /**
   * The page offers a sign-in only then: not for a host nit doesn't read, a pull request
   * that isn't there, or GitHub not answering.
   */
  signedOut: boolean;
  /**
   * Whether the branch has a pull request isn't known.
   */
  unanswered: boolean;
};

/**
 * The checkout the review is in.
 */
export type Local = {
  headSha: string;
  dirty: boolean;
};

/**
 * The reader's last submitted review, as the page's `MyReview`.
 */
export type MyReview = {
  state: "APPROVED" | "CHANGES_REQUESTED" | "COMMENTED" | "DISMISSED";
  /**
   * Milliseconds since 1970.
   */
  at: number | null;
  url: string;
};

export type Person = {
  login: string;
  avatar: string;
};

/**
 * A draft that wasn't posted, and why.
 */
export type PostFailure = {
  id: string;
  error: string;
};

/**
 * What became of a review, or of one comment, sent to GitHub: the page's `PostResult`.
 */
export type Posted = {
  url: string | null;
  posted: Array<string>;
  /**
   * Drafts posted as file comments because their lines are not in the pull request's diff.
   */
  asFileComments: Array<string>;
  failed: Array<PostFailure>;
  /**
   * Drafts on lines nit couldn't check against the pull request's newest commit, and why: not
   * sent, so still drafts. A line number from this checkout could be another line there.
   */
  unchecked: Array<PostFailure>;
  /**
   * Why GitHub did not publish the review, when it took the comments and refused the
   * verdict (approving your own pull request): they wait in your pending review there.
   */
  submitError?: string | null;
};

/**
 * The pull request, as the state has it.
 */
export type PullRequest = {
  /**
   * Its node id, for mutations.
   */
  id: string;
  number: number;
  title: string;
  url: string;
  state: string;
  headSha: string;
  /**
   * `origin/<base>`, where its own diff starts.
   */
  base: string | null;
  /**
   * Where its own diff starts in this checkout; none when its base was never fetched.
   */
  mergeBase: string | null;
};

/**
 * The state once connected: the pull request, its threads and checks, and the local checkout.
 */
export type Ready = {
  pr: PullRequest;
  viewer: string;
  threads: Array<Thread>;
  body: string;
  author: Person | null;
  draft: boolean;
  /**
   * Milliseconds since 1970.
   */
  openedAt: number | null;
  checks: Array<Check>;
  annotations: Array<CheckAnnotation>;
  /**
   * What reviews say so far, where the branch's rules ask for them; none where they don't.
   */
  decision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  myReview: MyReview | null;
  local: Local;
};

export type ReviewEvent = "COMMENT" | "APPROVE" | "REQUEST_CHANGES";

/**
 * A review thread already on the pull request. `line` is `None` for file-level or outdated
 * threads.
 */
export type Thread = {
  id: string;
  path: string;
  /**
   * nit-app's, which the page has from wire.ts.
   */
  side: Side;
  line: number | null;
  startLine: number | null;
  subject: ThreadSubject;
  resolved: boolean;
  outdated: boolean;
  comments: Array<ThreadComment>;
};

export type ThreadComment = {
  id: string;
  author: string;
  avatar: string | null;
  body: string;
  createdAt: string;
  url: string;
};

/**
 * Whether a thread is on lines or on the whole file.
 */
export type ThreadSubject = "line" | "file";

/**
 * Where a GitHub token comes from.
 */
export type TokenSource = "nit" | "gh";
