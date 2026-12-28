import { queryOptions } from "@tanstack/react-query";
import { Effect, Schema } from "effect";
import { Emitter } from "../lib/event";
import { noop } from "../lib/lifecycle";
import type { LoadEvent } from "../lib/work";
import type { EditorThemeFile } from "../services/editor-themes";
import {
  AgentRunStarted,
  isUnreachable,
  JobStarted,
  LanguageServersSaved,
  Locked,
  NeedsGitHub,
  PluginRunStarted,
  PostResult,
  Refused,
  rememberAsked,
  ScanAnswer,
  Unsure,
} from "./answers";
import type { Impact, Rating, SearchResult, Symbol as Sym, TokenDiff } from "./code";
import type { GitHubAccount, GitHubState, ReviewEvent } from "./github";
import type {
  AboutNit,
  AgentChoices,
  Asked,
  Bases,
  ConfigListing,
  ConfigSetting,
  ConflictFile,
  Conflicts,
  Context,
  Definitions,
  FileOwners,
  FilePeople,
  FindingGroup,
  Hover,
  IntelStatus,
  Introduced,
  KnownAgent,
  LanguageServers,
  Launchpad,
  Learned,
  LicenseStatus,
  MergeCheck,
  Models,
  OutsideSource,
  PluginList,
  PluginLog,
  References,
  RemovedMatch,
  ReviewMap,
  Scanners,
  ServerCheck,
  ServerPlaces,
  Waiting,
} from "./nit";
import { questions } from "./questions";
import type {
  Blame,
  CommandSettings,
  Commit,
  CommitSize,
  ConflictChecks,
  LineAuthors,
  LockfileChanges,
  StagedFile,
  Suggestions,
} from "./repo";
import type { Desk, Revert } from "./types";
import type {
  AgentRun,
  AiRuns,
  AskThread,
  AuthStatus,
  Draft,
  FileContents,
  Job,
  Lens,
  Prefs,
  ReviewData,
  Side,
} from "./wire";

/**
 * The review this page is for: its address on nit's server, `/r/<id>`, before every request it
 * makes. Empty on the Launchpad and Settings, whose requests are nit's own.
 */
export const base = location.pathname.match(/^\/r\/[^/]+/)?.[0] ?? "";

/** This page's review, by its id; null on the Launchpad and Settings. */
export const pageReview = base ? base.slice("/r/".length) : null;

/** Where to ask what one repository decides: a review of it, by id; this page's review by default. */
const at = (review?: string | null) => (review ? `/r/${review}` : base);

const unreachable = new Emitter<void>();
/** A request found no server to answer it. */
export const onDidNotReach = unreachable.event;

async function send(method: string, url: string, body?: unknown, signal?: AbortSignal): Promise<Response> {
  return fetch(url, {
    method,
    signal,
    headers: method === "GET" ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  }).catch((error: unknown) => {
    rememberAsked(error, said(method, url));
    if (isUnreachable(error)) unreachable.fire();
    throw error;
  });
}

/** A request by its whole URL: to nit's server itself (the licence, updates) or to a review named by `at`. */
async function request<T>(method: string, url: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const res = await send(method, url, body, signal);
  return read<T>(res.status, await res.json().catch(() => ({})), said(method, url));
}

/** A request as an error names it: which one, not which review or file it was about. */
const said = (method: string, url: string) => `${method} ${url.split("?")[0].replace(/^\/r\/[^/]+/, "")}`;

/** Why the server didn't do what it was asked, from its answer. */
function refusalOf(status: number, body: unknown, asked: string): Refused | Locked {
  const { error, locked, signedOut } = (body ?? {}) as {
    error?: string;
    locked?: { locked?: string };
    signedOut?: boolean;
  };
  if (status === 402) return new Locked(error ?? "AI features are part of nit Pro.", locked?.locked ?? "");
  return new Refused(error ?? `HTTP ${status}`, asked, status, signedOut === true);
}

/** What an answer holds, or its error thrown. */
function read<T>(status: number, body: unknown, asked: string): T {
  if (status >= 200 && status < 300) return body as T;
  throw refusalOf(status, body, asked);
}

/** A request whose answer is text; a refusal is read as any other's. */
async function textOf(method: string, url: string): Promise<string> {
  const res = await send(method, url);
  if (res.ok) return res.text();
  throw refusalOf(res.status, await res.json().catch(() => ({})), said(method, url));
}

/** A request about this page's review. */
const call = <T>(method: string, url: string, body?: unknown) => request<T>(method, base + url, body);

/** How AI asked for didn't start: locked in Community, refused, or no answer to say. */
export type NotStarted = Locked | Refused | Unsure;

/** Sends a change to `url`, with every way it can fail in its type. */
const post = Effect.fnUntraced(function* <A>(
  url: string,
  body: unknown,
  answer: Schema.ConstraintDecoder<A>,
): Effect.fn.Return<A, NotStarted> {
  const asked = said("POST", url);
  const unsure = (cause: unknown) => new Unsure({ asked, cause });
  const res = yield* Effect.tryPromise({ try: (signal) => send("POST", url, body, signal), catch: unsure });
  const told = yield* Effect.tryPromise({ try: () => res.json() as Promise<unknown>, catch: unsure });
  if (!res.ok) return yield* Effect.fail(refusalOf(res.status, told, asked));
  return yield* Schema.decodeUnknownEffect(answer)(told).pipe(Effect.mapError(unsure));
});

/** A change at nit's own address or `review`'s, as `change` makes one. */
const changeAt = <A>(review: string | null, url: string, body: unknown, answer: Schema.ConstraintDecoder<A>) =>
  unlocked(post(at(review) + url, body, answer), url);

/** Starts AI on this page's review. */
const start = <A>(url: string, body: unknown, answer: Schema.ConstraintDecoder<A>) => post(base + url, body, answer);

/** The same for what Community has too, where locked is a refusal like any other. */
const unlocked = <A>(posted: Effect.Effect<A, NotStarted>, url: string): Effect.Effect<A, Refused | Unsure> =>
  posted.pipe(Effect.catchTag("Locked", (e) => Effect.fail(new Refused(e.message, said("POST", url), 402))));

/**
 * A change that must not be made twice, as an Effect: its type says how it can fail, and whoever
 * runs it has to tell a refusal (not done) from no answer (perhaps done).
 */
const change = <A>(
  url: string,
  body: unknown,
  answer: Schema.ConstraintDecoder<A>,
): Effect.Effect<A, Refused | Unsure> => unlocked(post(base + url, body, answer), url);

/**
 * A question about this page's review, answered over its live connection, so a slow one holds up
 * no other (`questions.ts`); as a request while that connection is down. `signal` drops it.
 */
async function ask<T>(url: string, signal?: AbortSignal): Promise<T> {
  const answer = await questions.ask(url, signal);
  return answer
    ? read<T>(answer.status, answer.body, said("GET", url))
    : request<T>("GET", base + url, undefined, signal);
}

/** A server of yours as the form writes it (`conf/languages.rs`'s `Entry`). */
export type ServerEntry = {
  id: string;
  command: string[];
  extensions: Record<string, string>;
  /** JSON text, or empty. */
  initializationOptions: string;
};

/** Saving a server: what it was called, and the language it is added for, as its server or a linter. */
export type ServerSaving = {
  entry: ServerEntry;
  was: string | null;
  language: string | null;
  role: "server" | "linter" | null;
};

/** A package as `/api/package` describes it. */
export type PackageInfo = {
  eco: string;
  name: string;
  latest: string | null;
  description: string | null;
  license: string | null;
  deprecated: string | null;
  links: { label: string; url: string }[];
};

/**
 * `/api/notifications`: the system this nit runs on, and whether it shows nit's notifications:
 * `allowed`, `not-asked` (it asks the first time), `denied` (turned off for nit in the system's
 * settings), or `unavailable` (nothing to show them: an open tab stands in).
 */
export type NotificationStatus = { os: string; reach: "allowed" | "not-asked" | "denied" | "unavailable" };

/**
 * `/api/services-menu`: whether nit's Mac app offers Open in nit in every app's Services menu
 * (never elsewhere), the menu item's `title`, its `shortcut` as menus show it (`⌃⌥⌘O`; null for
 * none) and the one nit `suggested`.
 */
export type ServicesMenu =
  | { offered: false }
  | { offered: true; title: string; shortcut: string | null; suggested: string };

/**
 * The lines of a stream as they arrive. A line is kept in pieces until its end: the review's
 * line is tens of megabytes for a big change, and looking for its end in all of it again at
 * each piece read it over and over.
 */
export async function* linesOf(body: ReadableStream<BufferSource>): AsyncGenerator<string> {
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let pieces: string[] = [];
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    let rest = value;
    for (let newline = rest.indexOf("\n"); newline !== -1; newline = rest.indexOf("\n")) {
      pieces.push(rest.slice(0, newline));
      yield pieces.join("");
      pieces = [];
      rest = rest.slice(newline + 1);
    }
    if (rest) pieces.push(rest);
  }
}

/**
 * An answer that takes a while: the server reports each step as it starts and ends, one JSON line
 * each, and the answer comes last. One it refuses at once comes as any refusal does.
 */
async function told<T extends object>(
  method: "GET" | "POST",
  path: string,
  onStep: (e: LoadEvent) => void,
  body?: unknown,
): Promise<T> {
  const res = await send(method, path, body);
  if (!res.ok || !res.body) return read<T>(res.status, await res.json().catch(() => ({})), said(method, path));
  for await (const text of linesOf(res.body)) {
    const line = JSON.parse(text) as LoadEvent & { error?: string };
    if (line.error) throw new Refused(line.error, said(method, path), res.status);
    if (line.start === undefined && line.done === undefined) return line as T;
    onStep(line);
  }
  throw new Error("nit stopped before it had finished");
}

const reviewSteps = async (hide: string[], onStep: (e: LoadEvent) => void) =>
  (
    await told<{ review: ReviewData }>(
      "GET",
      `${base}/api/review?progress${hide.length ? `&hide=${hide.join(",")}` : ""}`,
      onStep,
    )
  ).review;

const q = (params: Record<string, string | number | undefined>) =>
  new URLSearchParams(
    Object.entries(params)
      .filter(([, v]) => v !== undefined)
      .map(([k, v]) => [k, String(v)]),
  );

export type At = { path: string; side: Side; line: number };

/** A span of the page's Effect code, as it ended. */
export type FinishedSpan = {
  name: string;
  traceId: string;
  spanId: string;
  parentSpanId: string | null;
  durationMs: number;
  /** Why it failed, when it did. */
  failure: string | null;
  attributes: Record<string, unknown>;
};

export const api = {
  /** `check` has nit ask Dodo about the key now, not at its next daily check. */
  license: (check = false) => request<LicenseStatus>("GET", check ? "/api/license?check" : "/api/license"),
  /** Updates nit and restarts its server, as `nit update` does; false when one is already under way. */
  update: () => request<{ started: boolean }>("POST", "/api/update", {}),
  /** Whether this device's system shows nit's notifications (`daemon/notify.rs`). */
  notifications: () => request<NotificationStatus>("GET", "/api/notifications"),
  /** Asks the system whether nit may notify: on a Mac, macOS asks you, once. */
  askNotifications: () => request<NotificationStatus>("POST", "/api/notifications/ask", {}),
  /** Shows a notification now, whatever the switches say. */
  testNotification: () => request<NotificationStatus & { shown: boolean }>("POST", "/api/notifications/test", {}),
  /** Opens the system's settings for nit's notifications (a Mac's System Settings). */
  openSystemNotifications: () => request<{ ok: true }>("POST", "/api/notifications/system", {}),
  /** Open in nit, in every app's Services menu on a Mac (`daemon/services_menu.rs`). */
  servicesMenu: () => request<ServicesMenu>("GET", "/api/services-menu"),
  /** Gives Open in nit nit's shortcut; refused when another service has it, by that one's name. */
  setServicesShortcut: () => request<ServicesMenu>("POST", "/api/services-menu/shortcut", {}),
  /** Opens System Settings at the keyboard's shortcuts, where Open in nit's is changed. */
  openShortcutSettings: () => request<{ ok: true }>("POST", "/api/services-menu/system", {}),
  /** This page is (or isn't) the window in front: nit never notifies about what you are looking at. */
  focus: (focused: boolean) => request<{ ok: true }>("POST", "/api/focus", { focused }).catch(() => undefined),
  /** `check` has nit ask GitHub for a newer release now, not at its next hourly look. */
  about: (check = false) => request<AboutNit>("GET", check ? "/api/about?check" : "/api/about"),
  /** The last lines nit's server logged. */
  log: () => request<{ lines: string }>("GET", "/api/log"),
  /** `CHANGES.md` as `version` has it: this nit's when null, else a newer release's. */
  changes: (version: string | null) =>
    request<{ version: string; text: string }>("GET", version ? `/api/changes/${version}` : "/api/changes"),
  /** Asks nit to update itself; how it goes arrives on the live connection. */
  startUpdate: () => unlocked(post("/api/update", {}, Schema.Unknown), "/api/update"),
  setLoginService: (on: boolean) => request<{ service: boolean }>("POST", "/api/service", { on }),
  /** "No" to the offer to start at login: it isn't made again. */
  declineLogin: () => request<unknown>("POST", "/api/service/declined", {}),
  activateLicense: (key: string) => request<LicenseStatus>("POST", "/api/license/activate", { key }),
  deactivateLicense: () => request<LicenseStatus>("POST", "/api/license/deactivate", {}),
  /** The settings and theme the server puts in a page before first paint, as it would now (`boot_script`). */
  bootScript: () => textOf("GET", "/api/boot.js"),
  launchpad: () => call<Launchpad>("GET", "/api/launchpad"),
  reviewMap: (id: string) => call<ReviewMap | null>("GET", `/api/launchpad/${id}/map`),
  /** Reads a review's change again from its folder; `read` is false when that is gone, or on another branch now. */
  readReview: (id: string) => call<{ read: boolean }>("POST", `/api/launchpad/${id}/read`, {}),
  archiveReview: (id: string, archived: boolean) =>
    call<{ ok: true }>("POST", `/api/launchpad/${id}/archive`, { archived }),
  /** Asked of nit itself, so a review's page can ask too. `fresh`: GitHub is asked now, for no kept answer. */
  waiting: (fresh = false) => request<Waiting>("GET", `/api/launchpad/waiting${fresh ? "?fresh=true" : ""}`),
  openReview: (clone: string, target: string, onStep: (e: LoadEvent) => void = noop) =>
    told<{ id: string }>("POST", "/api/open?progress", onStep, { clone, target }),
  /** Has a pull request's commits fetched before you open it. */
  openAhead: (clone: string, target: string) => request("POST", "/api/open/ahead", { clone, target }),
  /** Opens the review a link to a page of a repository names (`/github.com/acme/shop/blob/main/x.ts#L3`). */
  openLink: (link: string, onStep: (e: LoadEvent) => void) =>
    told<{ id: string; at: string }>("POST", "/api/open-link?progress", onStep, { link }),
  agent: () => ask<{ run: AgentRun | null }>("/api/agent"),
  applyAgent: (ids?: string[]) => start("/api/agent/apply", { ids }, AgentRunStarted),
  coreview: (lens: Lens = "general", scope: "new" | "all" = "new") =>
    start("/api/coreview", { lens, scope }, JobStarted),
  guide: () => start("/api/guide", {}, JobStarted),
  learn: () =>
    start("/api/learn", {}, JobStarted).pipe(
      Effect.catchTag("Refused", (e) => Effect.fail(e.signedOut ? new NeedsGitHub() : e)),
    ),
  ask: (b: { path: string; side: Side; start: number; end: number; question: string; followUp?: string | null }) =>
    start("/api/ask", b, JobStarted),
  job: () => ask<{ job: Job | null }>("/api/agent/job"),
  /** What co-review has learned from what you did with its proposals in this repository. */
  learned: (review?: string | null) => request<Learned>("GET", `${at(review)}/api/learned`),
  /** Forgets what co-review learned: the dismissals of one group of findings, or everything. */
  forgetLearned: (review?: string | null, group: FindingGroup | null = null) =>
    request<{ ok: true }>("DELETE", `${at(review)}/api/learned`, { group }),
  /** What the context store keeps in this repository: the agents' tool answers, and the programs they ran. */
  context: (review?: string | null) => request<Context>("GET", `${at(review)}/api/context`),
  /** Forgets the kept answers, or the programs agents ran. */
  forgetContext: (review: string | null, what: "answers" | "programs") =>
    request<{ ok: true }>("DELETE", `${at(review)}/api/context`, { what }),
  asks: () => ask<AskThread[]>("/api/asks"),
  deleteAsk: (id: string) => call<{ ok: true }>("DELETE", `/api/asks/${encodeURIComponent(id)}`),
  auth: () => call<AuthStatus>("GET", "/api/auth"),
  codexAuth: () => call<AuthStatus>("GET", "/api/auth/codex"),
  /** The other agents found on this machine, to pick as the reviewer by name. */
  agents: () => call<KnownAgent[]>("GET", "/api/agents"),
  /**
   * The models Settings can pick from, asked of their source: a provider's own list on the key
   * saved for it (`anthropic`, `openai`, `compatible`) or the agent itself (`claude`, `codex`).
   * `error` is why it couldn't be asked, in words for the row.
   */
  models: (source: string) => call<Asked<Models>>("GET", `/api/ai/models?${new URLSearchParams({ source })}`),
  /**
   * What an ACP agent lets you pick: asked of the agent, which is started for it. Named here, not
   * read from the saved prefs: Settings shows a pick before its save lands.
   */
  agentChoices: (agent: string, command: string) =>
    call<Asked<AgentChoices>>("GET", `/api/agents/choices?${new URLSearchParams({ agent, command })}`),
  saveCodexKey: (key: string | null) => call<{ hasKey: boolean }>("PUT", "/api/settings/codex-key", { key }),
  stopAgent: () => call<{ ok: true }>("POST", "/api/agent/stop", {}),
  undoAgent: () => call<{ restored: string[]; kept: string[] }>("POST", "/api/agent/undo", {}),
  agentChanges: () => textOf("GET", `${base}/api/agent/changes`),
  /** What your coding agent changed for a comment's reply `at`. */
  replyChanges: (id: string, at: number) =>
    textOf("GET", `${base}/api/drafts/${id}/changes?${new URLSearchParams({ at: String(at) })}`),
  desk: () => call<Desk>("GET", "/api/desk"),
  answerAgent: (id: string, body: string) => call<Draft>("POST", `/api/drafts/${id}/reply`, { body }),
  search: (query: string, regex: boolean, caseSensitive: boolean, after?: string) =>
    ask<SearchResult>(
      `/api/search?${q({ q: query, regex: regex ? 1 : undefined, case: caseSensitive ? 1 : undefined, after })}`,
    ),
  /** The lines the change removed from the base that hold the text: the search can't find them on disk. */
  searchRemoved: (query: string, regex = false, caseSensitive = false) =>
    ask<RemovedMatch[]>(
      `/api/search/removed?${q({ q: query, regex: regex ? 1 : undefined, case: caseSensitive ? 1 : undefined })}`,
    ),
  saveTheme: (theme: unknown) => call<{ ok: true }>("PUT", "/api/settings", { theme }),
  /** The fields of the layout given; the server keeps the ones left out. */
  saveLayout: (layout: unknown) => call<{ ok: true }>("PUT", "/api/settings", { layout }),
  savePrefs: (prefs: Partial<Prefs>) => call<Prefs>("PUT", "/api/settings/prefs", prefs),
  saveClaudeKey: (key: string | null) => call<{ hasKey: boolean }>("PUT", "/api/settings/claude-key", { key }),
  /** Every setting of config.toml: its key, default, value, whether it's changed, and what's wrong. */
  configListing: () => call<ConfigListing>("GET", "/api/config"),
  /** Sets one key in config.toml and answers with its entry; null takes the key out, so its default applies. */
  setConfig: (key: string, value: unknown) => call<ConfigSetting>("PUT", "/api/config", { key, value }),
  /** Opens config.toml in your editor, creating it when there is none. */
  openConfig: () => call<{ ok: true; file: string }>("POST", "/api/config/open", {}),
  /** The account at the GitHub host of `repo` (a review's id); outside a review, of your latest review's. */
  githubAccount: (repo?: string | null) =>
    call<GitHubAccount | null>("GET", `/api/settings/github?${q({ repo: repo ?? undefined })}`),
  saveGitHubToken: (token: string | null, repo?: string | null) =>
    call<GitHubAccount>("PUT", `/api/settings/github?${q({ repo: repo ?? undefined })}`, { token }),
  /** Your commands, and the ones in effect in `review`'s repository (yours alone without one). */
  commands: (review?: string | null) => request<CommandSettings>("GET", `${at(review)}/api/settings/commands`),
  saveCommands: (patch: Partial<Record<"checkout" | "editor", string | null>>, review?: string | null) =>
    request<CommandSettings>("PUT", `${at(review)}/api/settings/commands`, patch),
  openInEditor: (path: string, line: number) => call<{ ran: string }>("POST", "/api/open-in-editor", { path, line }),
  /** Shows a file or folder of the review in the system's file manager. */
  reveal: (path: string) => call<{ ok: true }>("POST", "/api/reveal", { path }),
  /** How AI runs now (`runs`), or null with `why` saying what is missing. */
  aiRuns: () => call<AiRuns>("GET", "/api/ai/runs"),
  compatibleKey: () => call<{ hasKey: boolean }>("GET", "/api/settings/compatible-key"),
  saveCompatibleKey: (key: string | null) => call<{ hasKey: boolean }>("PUT", "/api/settings/compatible-key", { key }),
  /** `have`: the patch the page has, by its fingerprint, which isn't sent again when it is still the one. */
  review: (hide: string[], have?: string) =>
    call<ReviewData>("GET", `/api/review?${q({ hide: hide.join(",") || undefined, have })}`),
  reviewSteps,
  /** The parts of the review's patch, by its fingerprint, for the files at these places in its list: a patch too big to come with the list comes a few files at a time. */
  reviewParts: (rev: string, at: number[]) =>
    ask<(string | null)[]>(`/api/review/parts?${q({ rev, at: at.join(",") })}`),
  file: (path: string, prev?: string) =>
    ask<FileContents>(`/api/file?${new URLSearchParams({ path, prev: prev ?? "" })}`),
  saveDraft: (d: Draft) => call<Draft>("PUT", "/api/drafts", d),
  deleteDraft: (id: string) => call("DELETE", `/api/drafts/${id}`, {}),
  applySuggestion: (id: string) => call("POST", `/api/drafts/${id}/apply`, {}),
  /** Writes one change's revert (or its undo) to the working tree. */
  revertChange: (path: string, r: Revert) => call("POST", "/api/revert", { path, ...r }),
  /** `rev`: the patch the page shows, which nit checks each file against before marking it. */
  setViewed: (paths: string[], viewed: boolean, rev: string) => call("POST", "/api/viewed", { paths, viewed, rev }),
  /** The colours of a theme your editor has installed. */
  editorTheme: (name: string) => ask<EditorThemeFile>(`/api/editor-theme?${q({ name })}`),
  viewedText: (path: string) => ask<{ text: string | null }>(`/api/viewed-text?${q({ path })}`),

  github: (fresh = false) => ask<GitHubState>(`/api/github${fresh ? "?fresh=1" : ""}`),
  /**
   * Reopens the review on the code as it is now (`/api/refresh`). `behind` says why a pull
   * request's checkout is still behind it, when nit left it there (your own changes or commits).
   */
  refresh: () => call<{ ok: true; behind?: string | null }>("POST", "/api/refresh"),
  /** Another review in this one's folder: a branch, a commit or a pull request, as `nit <target>` there. */
  openOther: (target: string) => call<{ id: string }>("POST", "/api/open", { target }),
  bases: () => call<Bases>("GET", "/api/bases"),
  /** The review of this folder compared with another base: a branch or a commit. */
  changeBase: (base: string) => call<{ id: string }>("POST", "/api/base", { base }),
  /**
   * Posts the drafts `ids` names, and no other the server may still hold. `single`: one comment,
   * posted at once with no verdict.
   */
  postReview: (event: ReviewEvent, summary: string, ids: string[], single = false) =>
    change("/api/github/review", { event, summary, ids, single }, PostResult),
  resolveThread: (id: string, resolved: boolean) => call("POST", `/api/github/threads/${id}/resolve`, { resolved }),

  /** Your plugins and their commands. Every review has them; Settings on its own page asks through the one it shows. */
  plugins: (review?: string | null) => request<PluginList>("GET", `${at(review)}/api/plugins`),
  /**
   * Starts a plugin's command: the run at once, how it goes on the live connection. `traceparent`
   * (W3C) is the page's span for it: the run, and every line it logs, join that trace.
   */
  runPlugin: (command: string, traceparent?: string) =>
    change("/api/plugins/run", { command, traceparent }, PluginRunStarted),
  /** The page's spans as they end: `nit --debug` prints them. Says whether it's watching. */
  reportSpans: (spans: FinishedSpan[]) => call<{ debug: boolean }>("POST", "/api/plugins/spans", { spans }),
  pluginLog: (name: string, review?: string | null) =>
    request<PluginLog>("GET", `${at(review)}/api/plugins/${encodeURIComponent(name)}/log`),
  /**
   * The review's security scan, started when its patch has none kept; `again` scans even so, and
   * `download` lets Trivy download its database first. It settles on the live connection.
   */
  scanSecurity: (again: boolean, download = false) => change("/api/security/scan", { again, download }, ScanAnswer),
  /** Every security scanner Settings lists, on and installed or not. */
  securityScanners: (review: string | null) => request<Scanners>("GET", `${at(review)}/api/security/scanners`),
  /** Turns a plugin that failed too often back on. */
  turnPluginOn: (name: string, review?: string | null) =>
    request<{ on: boolean }>("POST", `${at(review)}/api/plugins/${encodeURIComponent(name)}/on`, {}),
  /** Shows the plugins folder in your file manager, made first when there's none. */
  openPluginsFolder: (review?: string | null) => request<{ ok: true }>("POST", `${at(review)}/api/plugins/folder`, {}),
  /** Shows a plugin's folder in your file manager. */
  openPluginFolder: (name: string, review?: string | null) =>
    request<{ ok: true }>("POST", `${at(review)}/api/plugins/${encodeURIComponent(name)}/folder`, {}),
  /** Opens a plugin's plugin.lua in your editor, at its error's line when it can't be read. */
  openPluginSource: (name: string, review?: string | null) =>
    request<{ ok: true }>("POST", `${at(review)}/api/plugins/${encodeURIComponent(name)}/source`, {}),

  symbols: (path: string, prev?: string, includeOld = true) =>
    ask<{ new: Sym[] | null; old: Sym[] | null }>(`/api/symbols?${q({ path, prev, old: includeOld ? undefined : 0 })}`),
  /** How large a file is on each side, in bytes; null where it isn't. */
  fileSizes: (path: string, prev?: string) =>
    ask<{ old: number | null; new: number | null }>(`/api/sizes?${q({ path, prev: prev ?? "" })}`),
  lockfile: (path: string, prev?: string) =>
    ask<LockfileChanges | null>(`/api/lockfile?${q({ path, prev: prev ?? "" })}`),
  /** Every file git tracks here. */
  allFiles: () => ask<string[]>("/api/files/all"),
  /** `own`: the review's commits; false when it has none and these are the branch's latest. */
  commits: () => ask<{ own: boolean; commits: Commit[] }>("/api/commits"),
  commitSizes: () => ask<Record<string, CommitSize>>("/api/commits/sizes"),
  commitPatch: (sha: string) => ask<string>(`/api/commits/patch?${q({ sha })}`),
  blame: (path: string) => ask<Blame>(`/api/blame?${q({ path })}`),
  /** A file's owners, from the repository's CODEOWNERS file: no history is read. */
  owners: (path: string) => ask<FileOwners>(`/api/owners?${q({ path })}`),
  /** Who knows a file: its owners, and who changed the lines the review touches and keeps the file. */
  filePeople: (path: string) => ask<FilePeople>(`/api/people/file?${q({ path })}`),
  /** The reviewers nit suggests, and why. */
  suggestions: () => ask<Suggestions>("/api/people"),
  /** Who last changed each line of a file of the review, on both sides. */
  lineAuthors: (path: string) => ask<LineAuthors>(`/api/people/lines?${q({ path })}`),
  files: (query: string) => ask<string[]>(`/api/files?${q({ q: query })}`),
  tokenDiff: (path: string) => ask<TokenDiff | null>(`/api/token-diff?${q({ path })}`),
  impact: (signal?: AbortSignal) => ask<Impact>("/api/impact", signal),
  /** How much the change asks of its reviewer (`server/rating.rs`). */
  rating: (signal?: AbortSignal) => ask<Rating>("/api/rating", signal),
  /** The errors the change introduces, by the language servers (`server/intel.rs`). */
  introduced: () => ask<Introduced>("/api/introduced"),
  merge: (signal?: AbortSignal) => ask<MergeCheck>("/api/merge", signal),
  conflicts: () => ask<Conflicts>("/api/conflicts"),
  stagedFile: (path: string) => ask<StagedFile>(`/api/conflicts/staged?${q({ path })}`),
  conflictFile: (path: string) => ask<ConflictFile>(`/api/conflicts/file?${q({ path })}`),
  /** Writes a path's result, or takes a side or deletes it, and stages it. */
  resolveConflict: (body: { path: string; seen: string; text?: string; take?: "ours" | "theirs" | "delete" }) =>
    call<{ ok: true }>("POST", "/api/conflicts/resolve", body),
  /** Stages a file nit resolved as it is now: a generated one, made again. */
  stageConflict: (path: string) => call<{ ok: true }>("POST", "/api/conflicts/stage", { path }),
  /** Starts merging the review's base into its branch, stopped before the commit. */
  startMerge: () => call<{ ok: true }>("POST", "/api/conflicts/merge", {}),
  /** Ends the merge under way: the checkout back as it was before it. */
  abortMerge: () => call<{ ok: true }>("POST", "/api/conflicts/abort", {}),
  startOverConflict: (path: string) => call<{ ok: true }>("POST", "/api/conflicts/start-over", { path }),
  /** Says a file is generated in the repository's `.nit/config.toml`; answers with that file's path. */
  markGenerated: (path: string) => call<{ ok: true; file: string }>("POST", "/api/conflicts/generated", { path }),
  checkConflict: (path: string, text: string) => call<ConflictChecks>("POST", "/api/conflicts/check", { path, text }),
  // What a lookup asks: `signal` drops the question on the server too.
  identifiers: (at: At, signal?: AbortSignal) =>
    ask<{ name: string; col: number }[]>(`/api/identifiers?${q(at)}`, signal),
  definition: (at: At, by: { name: string } | { col: number }, signal?: AbortSignal) =>
    asked(ask<Definitions>(`/api/definition?${q({ ...at, ...by })}`, signal)),
  /** What only a language server answers: the type's definition, implementations, callers. */
  places: (kind: "type-definition" | "implementations" | "callers", at: At, col: number, signal?: AbortSignal) =>
    asked(ask<ServerPlaces>(`/api/${kind}?${q({ ...at, col })}`, signal)),
  outside: (id: number) => ask<OutsideSource>(`/api/outside?${q({ id })}`),
  /** A package's card from its registry (npm, crates.io, Go's proxy, PyPI); asked on ⌘-click only. */
  packageInfo: (eco: string, name: string, spec = "") => ask<PackageInfo>(`/api/package?${q({ eco, name, spec })}`),
  hover: (at: At, col: number, signal?: AbortSignal) => asked(ask<Hover>(`/api/hover?${q({ ...at, col })}`, signal)),
  /** Installs the checkout's own packages (no install scripts) and restarts the TypeScript server. */
  installPackages: () => call<{ installed: boolean }>("POST", "/api/packages/install"),
  /** `at`: where the name was asked about, for a file only a language server reads. */
  references: (name: string, at: At & { col?: number }, signal?: AbortSignal) =>
    asked(ask<References>(`/api/references?${q({ name, ...at })}`, signal)),
  /** `all`: every server nit has, not only this repository's languages (Settings). */
  intelStatus: (path?: string, all?: boolean, review?: string | null) =>
    request<IntelStatus>("GET", `${at(review)}/api/intel/status?${q({ path, all: all ? 1 : undefined })}`),
  intelSwitch: (id: string, on: boolean, review?: string | null) =>
    request<{ enabled: string[] }>("POST", `${at(review)}/api/intel/switch`, { id, on }),
  /** Starts installing a server on this machine, with nit's own command for it; `intelStatus` says how it goes. */
  intelInstall: (id: string, review?: string | null) =>
    request<{ installing: boolean }>("POST", `${at(review)}/api/intel/install`, { id }),
  /** Each language's server and linters, and your own servers; as `review`'s repository has them, or with none. */
  languageServers: (review: string | null) => request<LanguageServers>("GET", `${at(review)}/api/language-servers`),
  /** What nit says of a server you are writing, before it is saved: nothing is written. */
  checkServer: (entry: ServerEntry, was: string | null, review: string | null) =>
    request<ServerCheck>("POST", `${at(review)}/api/language-servers/check`, { entry, was }),
  /** The server that answers for `language`; null puts back nit's choice. */
  chooseServer: (language: string, server: string | null, review: string | null) =>
    changeAt(review, "/api/language-servers/choose", { language, server }, LanguageServersSaved),
  /** Your server written whole (renamed from `was`), and chosen for `language` or added as its linter. */
  saveServer: (saving: ServerSaving, review: string | null) =>
    changeAt(review, "/api/language-servers/save", saving, LanguageServersSaved),
  /** Your server gone, and every place that named it. */
  removeServer: (id: string, review: string | null) =>
    changeAt(review, "/api/language-servers/remove", { id }, LanguageServersSaved),
  /** One of yours checks `language`'s files beside its server, or stops. */
  lintWith: (language: string, id: string, on: boolean, review: string | null) =>
    changeAt(review, "/api/language-servers/lint", { language, id, on }, LanguageServersSaved),
};

const intelAsked = new Emitter<void>();
/** Fires after a question that may have started a language server: the status line asks again. */
export const onDidAskIntel = intelAsked.event;
function asked<T>(answer: Promise<T>): Promise<T> {
  void answer.finally(() => intelAsked.fire()).catch(noop);
  return answer;
}

// What nit's pages and the menu bar's panel both ask. Here and not in `query.ts`, whose other queries
// bring the review's state with them: the panel is kept open for days, and loads none of it.

/** The reviews nit remembers, and its version. */
export const remembered = queryOptions({ queryKey: ["launchpad"], queryFn: api.launchpad });

/** The pull requests that ask for your review. The server keeps GitHub's answer for half a minute. */
export const waitingForYou = queryOptions({
  queryKey: ["waiting"],
  queryFn: () => api.waiting(),
  staleTime: 30_000,
  refetchInterval: 60_000,
});

/** Which edition nit is can't be read yet: your system is asking whether nit may read its keychain. */
export class KeychainWaits extends Error {
  constructor() {
    super("Answer your system's keychain prompt first.");
    this.name = "KeychainWaits";
  }
}

/** The licence, once it is known; `check` has nit ask Dodo about the key now. */
export async function readLicense(check = false) {
  const license = await api.license(check);
  if (license.keychainWaiting) throw new KeychainWaits();
  return license;
}

/** Community or Pro. The server decides, so an answer serves for a while; a key changed here is put in (`LicenseSettings.tsx`). */
export const licenseQuery = queryOptions({
  queryKey: ["license"],
  queryFn: () => readLicense(),
  staleTime: 60_000,
  retry: false,
});
