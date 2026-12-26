import { Data, Schema } from "effect";

/**
 * What nit's server answers, checked as it arrives: an answer that doesn't fit is an error where
 * it came in, not a surprise in whatever reads it later. The types come from here.
 */

/** What became of a review, or of one comment, sent to GitHub. */
export const PostResult = Schema.Struct({
  url: Schema.NullOr(Schema.String),
  posted: Schema.Array(Schema.String),
  /** Drafts posted as file comments because their lines aren't in the PR's diff. */
  asFileComments: Schema.Array(Schema.String),
  failed: Schema.Array(Schema.Struct({ id: Schema.String, error: Schema.String })),
  /** GitHub took the comments and refused the verdict: they wait in your pending review there. */
  submitError: Schema.optional(Schema.NullOr(Schema.String)),
});
export type PostResult = typeof PostResult.Type;

/** Why a plugin's command couldn't do it, in the kinds nit shows the same way for every plugin. */
export const PluginFault = Schema.Struct({
  kind: Schema.Literals([
    "forbidden",
    "not_found",
    "rate_limited",
    "offline",
    "unavailable",
    "invalid",
    "failed",
    "too_long",
    "stopped",
  ]),
  /** The plugin's own words, or the error Lua gave. */
  message: Schema.String,
  /** rate_limited: when it may be tried again (ms). */
  retryAt: Schema.NullOr(Schema.Number),
});
export type PluginFault = typeof PluginFault.Type;

/** One run of a plugin's command (`nit_app::types::PluginRun`). */
export const PluginRun = Schema.Struct({
  id: Schema.String,
  plugin: Schema.String,
  label: Schema.String,
  command: Schema.String,
  title: Schema.String,
  state: Schema.Literals(["running", "done", "failed", "cancelled"]),
  startedAt: Schema.Number,
  /** The trace the run joined: the page's span for it, and the plugin's log lines for it. */
  traceId: Schema.String,
  /** What the command says it's doing, while it runs. */
  progress: Schema.NullOr(Schema.String),
  fault: Schema.NullOr(PluginFault),
});
export type PluginRun = typeof PluginRun.Type;

export const PluginRunStarted = Schema.Struct({ run: PluginRun });

export const TrivyLevel = Schema.Literals(["critical", "high", "medium", "low"]);
export type TrivyLevel = typeof TrivyLevel.Type;

/** One thing Trivy found (`nit_app::types::TrivyFinding`). */
export const TrivyFinding = Schema.Struct({
  path: Schema.String,
  line: Schema.Number,
  end: Schema.Number,
  severity: TrivyLevel,
  /** A CVE, a secret's kind, a misconfiguration's id. */
  rule: Schema.String,
  title: Schema.String,
  url: Schema.NullOr(Schema.String),
});
export type TrivyFinding = typeof TrivyFinding.Type;

/** The review's Trivy scan (`nit_app::types::TrivyScan`). */
export const TrivyScan = Schema.Struct({
  /** Counts each change to the scan: news can pass the answer that started it, and the later one counts. */
  seq: Schema.Number,
  /** `needs_database`: Trivy hasn't its vulnerability database yet, and nit asks before it downloads it. */
  state: Schema.Literals(["off", "missing", "needs_database", "running", "done", "failed"]),
  /** The patch and settings it was for. */
  key: Schema.String,
  startedAt: Schema.Number,
  tookMs: Schema.NullOr(Schema.Number),
  /** In the changed files, worst first. */
  findings: Schema.Array(TrivyFinding),
  /** Findings in files the change leaves alone. */
  outside: Schema.Number,
  error: Schema.NullOr(Schema.String),
});
export type TrivyScan = typeof TrivyScan.Type;

export const TrivyAnswer = Schema.Struct({ scan: Schema.NullOr(TrivyScan) });

/** What went wrong, in the error's own words. */
export const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** nit's server answered a request with an error: its reason, and for a report, what was asked of it. */
export class Refused extends Error {
  readonly _tag = "Refused";
  constructor(
    message: string,
    /** The request, without what was asked about: `GET /api/file`. */
    readonly asked: string,
    readonly status: number,
  ) {
    super(message);
    this.name = "Refused";
  }
}

/**
 * A change was sent and no answer nit can read came back: the connection was lost, or the answer
 * makes no sense. It may have been done all the same, so it isn't simply tried again.
 */
export class Unsure extends Data.TaggedError("Unsure")<{ asked: string; cause: unknown }> {}

/** The requests no server answered, by the error each failed with: what a report says was asked. */
const unanswered = new WeakMap<object, string>();
export const rememberAsked = (error: unknown, asked: string) => {
  if (error instanceof Error) unanswered.set(error, asked);
};
export const askedOf = (error: unknown) =>
  error instanceof Refused ? error.asked : error instanceof Error ? (unanswered.get(error) ?? null) : null;

/**
 * The page couldn't reach nit's server: a request that failed, or a part of the page that didn't
 * load (as Chrome, Firefox and Safari each say it). Anything else broke in the page itself.
 */
export const isUnreachable = (error: unknown) =>
  error instanceof TypeError &&
  /failed to fetch|networkerror|load failed|dynamically imported module|module script failed/i.test(error.message);
