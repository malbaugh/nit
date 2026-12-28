import { Data, Schema } from "effect";
import type * as GitHub from "./github";
import type * as Nit from "./nit";
import type * as Wire from "./wire";
import type { AgentRun, Job, RunState } from "./wire";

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
  /** Drafts on lines nit couldn't check against the PR's newest commit: not sent, still drafts. */
  unchecked: Schema.Array(Schema.Struct({ id: Schema.String, error: Schema.String })),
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

export const SecurityLevel = Schema.Literals(["critical", "high", "medium", "low"]);
export type SecurityLevel = typeof SecurityLevel.Type;

/** One thing a scanner found (`nit_app::types::SecurityFinding`). */
export const SecurityFinding = Schema.Struct({
  /** The scanner that found it, by its id. */
  scanner: Schema.String,
  path: Schema.String,
  line: Schema.Number,
  end: Schema.Number,
  severity: SecurityLevel,
  /** A CVE, a secret's kind, a misconfiguration's id. */
  rule: Schema.String,
  title: Schema.String,
  url: Schema.NullOr(Schema.String),
});
export type SecurityFinding = typeof SecurityFinding.Type;

export const ScannerState = Schema.Literals([
  "off",
  "missing",
  "needs_database",
  "running",
  "done",
  "failed",
  "no_access",
  "disabled",
]);
export type ScannerState = typeof ScannerState.Type;

/** One scanner's run in a scan (`nit_app::types::ScannerRun`). */
export const ScannerRun = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  source: Schema.Literals(["nit", "plugin", "github"]),
  state: ScannerState,
  tookMs: Schema.NullOr(Schema.Number),
  found: Schema.Number,
  /** What went wrong, in plain words. */
  error: Schema.NullOr(Schema.String),
  /** The way out, as a command: the install, or the scope for GitHub. */
  fix: Schema.NullOr(Schema.String),
  /** Where the way out is: the install guide of one that's missing, or GitHub's page for its alerts. */
  link: Schema.NullOr(Schema.String),
});
export type ScannerRun = typeof ScannerRun.Type;

/** The review's security scan (`nit_app::types::SecurityScan`). */
export const SecurityScan = Schema.Struct({
  /** Counts each change to the scan: news can pass the answer that started it, and the later one counts. */
  seq: Schema.Number,
  /** The patch and settings it was for. */
  key: Schema.String,
  startedAt: Schema.Number,
  scanners: Schema.Array(ScannerRun),
  /** Every scanner's, in the changed files, worst first. */
  findings: Schema.Array(SecurityFinding),
  /** Findings in files the change leaves alone. */
  outside: Schema.Number,
});
export type SecurityScan = typeof SecurityScan.Type;

export const ScanAnswer = Schema.Struct({ scan: Schema.NullOr(SecurityScan) });

/** A change to the language servers was written to config.toml (`server/languages.rs`). */
export const LanguageServersSaved = Schema.Struct({ saved: Schema.Boolean });
export type LanguageServersSaved = typeof LanguageServersSaved.Type;

const RunStateSchema = Schema.Literals(["running", "done", "stopped", "failed", "undone"]);

/** What names a run or a job and says how it stands: the rest of it is drawn as the live stream sends it. */
const isUnderWay = Schema.is(Schema.Struct({ id: Schema.String, state: RunStateSchema }));
export const JobStarted = Schema.Struct({ job: Schema.declare((job): job is Job => isUnderWay(job)) });
export const AgentRunStarted = Schema.Struct({ run: Schema.declare((run): run is AgentRun => isUnderWay(run)) });

/** A schema's type as the generated one would be, were it not read-only. */
type Writable<T> = T extends readonly (infer U)[]
  ? Writable<U>[]
  : T extends object
    ? { -readonly [K in keyof T]: Writable<T[K]> }
    : T;
/** True when each of `A` and `B` fits the other. */
type Same<A, B> = [Writable<A>] extends [B] ? ([B] extends [Writable<A>] ? true : false) : false;
/** Compiles only when every element is true. */
type AllTrue<T extends true[]> = T;
/**
 * Each schema above checks what the server sends, as the Rust writes it: wire.ts from
 * crates/nit-app/src/types.rs, github.ts from crates/nit-repo/src/github, nit.ts from crates/nit. This fails to compile
 * where the two differ.
 */
export type SchemasMatchTheWire = AllTrue<
  [
    Same<PostResult, GitHub.Posted>,
    Same<PluginFault, Wire.PluginFault>,
    Same<PluginRun, Wire.PluginRun>,
    Same<SecurityLevel, Wire.SecurityLevel>,
    Same<SecurityFinding, Wire.SecurityFinding>,
    Same<ScannerRun, Wire.ScannerRun>,
    Same<SecurityScan, Wire.SecurityScan>,
    Same<typeof ScanAnswer.Type, Nit.ScanAnswer>,
    Same<typeof RunStateSchema.Type, RunState>,
    Same<LanguageServersSaved, Nit.LanguageServersSaved>,
  ]
>;

/** What went wrong, in the error's own words; `otherwise` for what isn't an Error. */
export const reasonOf = (error: unknown, otherwise = String(error)) =>
  error instanceof Error ? error.message : otherwise;

/** nit's server answered a request with an error: its reason, and for a report, what was asked of it. */
export class Refused extends Error {
  readonly _tag = "Refused";
  constructor(
    message: string,
    /** The request, without what was asked about: `GET /api/file`. */
    readonly asked: string,
    readonly status: number,
    /** It needs GitHub, and no sign-in was found. */
    readonly signedOut = false,
  ) {
    super(message);
    this.name = "Refused";
  }
}

/** AI features are part of nit Pro and this nit is Community: the server's reason, for a toast. */
export class Locked extends Error {
  readonly _tag = "Locked";
  constructor(
    message: string,
    readonly reason: string,
  ) {
    super(message);
  }
}

/** What was asked reads GitHub, and nit isn't signed in to it. */
export class NeedsGitHub extends Data.TaggedError("NeedsGitHub") {}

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
