import type { FileDiffMetadata } from "@pierre/diffs";
import type { AgentNews, AnswerAt } from "~/modules/ai/agent-news";
import type { Problem } from "~/modules/report/report";
import type { LoadStep } from "../lib/work";
import type { PluginRun, TrivyScan } from "../server/answers";
import type {
  AgentEvent,
  AgentRun,
  AskThread,
  CodeChange,
  Desk,
  Draft,
  FileCategory,
  GitHubState,
  Job,
  Location,
  Prefs,
  ReviewData,
  ReviewEvent,
  Side,
} from "../server/types";
import { initialLayout } from "../services/layout-service";
import { initialPreferences } from "../services/preferences-service";
import {
  isCodeInAddress,
  lastSeen,
  openedWith,
  panelInAddress,
  searchInAddress,
  settingsPageInAddress,
} from "./last-seen";
import { type StatePatch, Store, useStoreSelector } from "./service";

export type Point = { side: Side; line: number };
/** Side panel widths in px; saved in nit's database so every repo and reload keeps them. */
export type Widths = { files: number; outline: number };

/** One line of the agent's live activity: a file it read or edited, or something it said. */
export type AgentActivity = { kind: "tool"; tool: string; target: string } | { kind: "text"; text: string };

/** A file outside the review, opened read-only from a definition or reference. */
export type Browse = { path: string; line: number; lines: number };
export type Style = "split" | "unified";

/** The inline panel under a line for definitions, references, or picking which word to look up. */
/** The questions a peek of places answers. */
export type Ask = "definition" | "type" | "implementations" | "callers";

export type Peek = {
  at: Point;
  path: string;
  status: "loading" | "ready" | "error";
  error?: string;
} & (
  | { kind: "pick"; mode: "references" | Ask; identifiers: { name: string; col: number }[] }
  | {
      kind: "definition";
      /** Which question: the definition, the type's, implementations, or callers. */
      what: Ask;
      name: string | null;
      results: Location[];
      /** Who answered: a language server, nit's own reading, or nobody yet. */
      source: "lsp" | "tree-sitter" | null;
      /** The server's signature for the name, its hover's first code line. */
      signature: string | null;
      /** Why there is no answer, when a server said. */
      note?: string;
    }
  | {
      kind: "references";
      name: string;
      changed: Location[];
      untouched: Location[];
      text: Location[];
      truncated: boolean;
    }
);

/** One step of the first load, for the loader: what is being done, and once done, what came of it. */

/** What a conflict was resolved to, and how: a side, both in an order, or typed. */
export type ConflictPick = {
  text: string;
  how: "ours" | "theirs" | "ours-theirs" | "theirs-ours" | "edited" | "rule";
  /** For "rule": the rule's name. */
  rule?: string;
};

export type ConflictSession = {
  path: string | null;
  /** The conflict in focus, counted within the file. */
  at: number;
  /** By path, one entry per conflict; null until something is picked. */
  picks: Record<string, (ConflictPick | null)[]>;
  /** The picks of a file as they were before each change, newest last. */
  undo: { path: string; picks: (ConflictPick | null)[] }[];
};

export type State = {
  data: ReviewData | null;
  /** The first load's steps so far; the last one is running until it is done. */
  loading: LoadStep[];
  error: { cause: unknown } | null;
  files: FileDiffMetadata[];
  current: number;
  style: Style;
  /** A changed picture shows its pixel diff instead of before and after. */
  imageDiff: boolean;
  sidebar: boolean;
  viewed: Set<string>;
  /** Changed files that aren't the change itself (generated, tests, docs). */
  categories: Record<string, FileCategory>;
  /** Files you marked viewed that have changed since: to look at again. */
  changedSinceViewed: Set<string>;
  /** The file whose diff shows only what changed since you viewed it. */
  sinceViewed: string | null;
  drafts: Draft[];
  /** Where the line cursor is, and where a range started (shift + arrows). */
  cursor: Point | null;
  anchor: Point | null;
  /**
   * The cursor while nobody has moved it yet (where a file opens) or after a click elsewhere: it
   * keeps its place for the keys, but isn't drawn. Any move puts a new point in `cursor`, and shows it.
   */
  quietCursor: Point | null;
  /** The diff on screen has room for two columns: Toggle split is off while it hasn't. */
  splitFits: boolean;
  editing: string | null;
  /** The comment last gone to: a new object each time, so going to it again brings it up again. */
  shown: { id: string } | null;
  focused: string | null;
  saving: Record<string, "saving" | "error">;
  palette: "all" | "files" | "symbols" | "line" | "bases" | null;
  peek: Peek | null;
  /** Symbols per file path, from the server's tree-sitter parse. */
  /** The review's version (a hash of its diff): what cached server data is keyed by. */
  rev: string;
  outlineOpen: boolean;
  /** The window is too narrow for side panels: the file tree and the outline open over the code. */
  narrow: boolean;
  /** In a narrow window, the panel open over the code. */
  overlay: "files" | "outline" | null;
  /** Focus mode (z): the diff alone in a column, the panels and the header's tools put away. Not saved. */
  focusMode: boolean;
  /** The review sheet: every draft by file, before posting. */
  reviewOpen: boolean;
  /** The review being written, shared by the review sheet and the pull request panel. */
  reviewSummary: string;
  reviewVerdict: ReviewEvent;
  /** What is on its way to the pull request and what didn't go: `review-post-machine.ts` sets it. */
  post: Post;
  settingsOpen: boolean;
  /** A newer nit, when one is out (the palette offers it until it's installed), the one it would
   * replace, and whether nit is set to install it itself. */
  /** The release notes shown (`WhatsNew.tsx`): those after `from` up to `to` (this nit when null);
   * `upcoming` when `to` is a newer nit, not installed yet. */
  /** A bug report being written, and the error it is about when one led to it. */
  report: { problem: Problem | null } | null;
  whatsNew: { from: string | null; to: string | null; upcoming: boolean } | null;
  /** nit's server has gone unanswered for a few seconds (`connection-service.ts`): the bar says so. */
  unreachable: boolean;
  /** nit is updating itself: the step it is on and when it began, as the server says. */
  updating: {
    stage: Extract<AgentEvent, { type: "update-progress" }>["stage"];
    done: number;
    total: number;
    since: number;
  } | null;
  /** Why the last update didn't happen, until the next try. */
  updateFailed: string | null;
  /** The update badge's popover is open. */
  updateOpen: boolean;
  /** The settings section shown, kept between openings. */
  settingsSection: "appearance" | "diff" | "license" | "reviewer" | "github" | "commands";
  /** The Settings page shown, by its id: part of the address, so Back and a reload keep it. */
  settingsPage: string;
  /** The search screen replaces the diff; its query lives in the URL (?search=…). */
  searchOpen: boolean;
  search: { query: string; regex: boolean; caseSensitive: boolean };
  /** The search text stays marked in the code you open from it, until Esc. */
  marking: boolean;
  /** Claude needs signing in; `retry` reruns what failed once it is. */
  signIn: { retry: (() => void) | null } | null;
  /** Your preferences (the settings screen), saved for every review. */
  prefs: Prefs;
  /** Conversations with Claude in this review, newest first. */
  asks: AskThread[];
  browse: Browse | null;
  /** The agent's current or last pass (agent.ts on the server), its live activity, the panel. */
  agent: AgentRun | null;
  agentActivity: AgentActivity[];
  agentOpen: boolean;
  /** The People tab beside the code: who knows the code the review changes. */
  peopleOpen: boolean;
  /** The last co-review's card, open from the file list's foot or the toast that ends one. */
  /** The pull request drawer: description and checks. */
  prOpen: boolean;
  /** The commits of the review are shown in place of the code. */
  commitsOpen: boolean;
  /** The commit the Commits page shows; none for the newest. */
  pickedCommit: string | null;
  /** The box that submits your review, open from the title bar. */
  submitOpen: boolean;
  /** Which files the left pane lists; null until picked: the changed ones, or every file when nothing changed. */
  fileScope: "changed" | "all" | null;
  /** Where the Review sheet opens: at your questions, from the sidebar's button. */
  reviewAt: "questions" | null;
  /** Claude's co-review or question in progress, or the last one. */
  job: Job | null;
  /** Each plugin's command running now, or the one that failed and why, by plugin. */
  pluginRuns: Record<string, PluginRun>;
  /** The review's Trivy scan, once there is one. */
  trivy: TrivyScan | null;
  /** Trivy's findings are open in the status bar. */
  trivyOpen: boolean;
  /** The lines an "Ask Claude" box is open on, before (or between) questions. */
  /** The ask box's lines; `thread` shows that conversation (one reopened from the list). */
  asking: { path: string; side: Side; start: number; end: number; thread?: string } | null;
  /** "agent" shows only the last pass's changes instead of the review's diff. */
  view: "review" | "agent" | "conflicts";
  /** With view "agent": what your coding agent changed for these answers instead. */
  changesOf: AnswerAt[] | null;
  /** Your coding agent's place in the review (`nit mcp`'s comments and reply). */
  desk: Desk;
  /** What your coding agent changed that you haven't looked at yet (agent-news.ts). */
  agentNews: AgentNews | null;
  /** The comment whose answer to your agent is being written. */
  answering: string | null;
  /** The conflict view: the file and conflict in focus, and what was picked for each conflict. */
  conflict: ConflictSession;
  /** A draft's lines being edited in the diff to make its suggestion (suggest.ts). */
  suggesting: { draftId: string; path: string; start: number; end: number; ending: boolean } | null;
  widths: Widths;
  /** The pull request and its existing threads; null until the first answer from the server. */
  github: GitHubState | null;
  /** The code changed underneath the review since it loaded: a marker until you refresh. */
  stale: CodeChange | null;
  /** Comments that arrived while the review was open, until you look at their thread. */
  freshComments: Set<string>;
  /** Files shown whole (every unchanged line expanded), by path. */
  fullFiles: Set<string>;
};

export const NOTHING_POSTED: Post = { sending: null, notPosted: null, held: false, refused: {} };

const initialState: State = {
  ...initialLayout(),
  // From the first frame, so no bar or pane is drawn only to go.
  focusMode: initialPreferences().focus && isCodeInAddress(),
  data: null,
  // After what it took to open it, the page itself: it has loaded by now, and took as long as it took.
  loading: [...openedWith, { label: "Loading nit", startedAt: 0, done: true, ms: Math.round(performance.now()) }],
  error: null,
  files: [],
  current: 0,
  viewed: new Set(),
  changedSinceViewed: new Set(),
  sinceViewed: null,
  categories: {},
  drafts: [],
  cursor: null,
  anchor: null,
  quietCursor: null,
  splitFits: true,
  editing: null,
  shown: null,
  focused: null,
  saving: {},
  palette: null,
  peek: null,
  rev: "",
  reviewOpen: panelInAddress() === "review",
  reviewSummary: "",
  reviewVerdict: "COMMENT",
  post: NOTHING_POSTED,
  settingsOpen: panelInAddress() === "settings",
  report: null,
  whatsNew: null,
  unreachable: false,
  updating: null,
  updateFailed: null,
  updateOpen: false,
  settingsSection: "appearance",
  settingsPage: (panelInAddress() === "settings" && settingsPageInAddress()) || "appearance",
  searchOpen: searchInAddress() !== null,
  search: searchInAddress() ?? { query: "", regex: false, caseSensitive: false },
  marking: false,
  signIn: null,
  asks: [],
  prefs: initialPreferences(),
  browse: null,
  agent: null,
  agentActivity: [],
  agentOpen: panelInAddress() === "ai",
  peopleOpen: false,
  prOpen: panelInAddress() === "pr",
  commitsOpen: panelInAddress() === "commits",
  pickedCommit: null,
  submitOpen: false,
  fileScope: null,
  reviewAt: null,
  job: null,
  pluginRuns: {},
  trivy: null,
  trivyOpen: false,
  asking: null,
  view: "review",
  changesOf: null,
  desk: { listening: false, working: [] },
  agentNews: null,
  answering: null,
  conflict: { path: null, at: 0, picks: {}, undo: [] },
  suggesting: null,
  github: lastSeen?.github ?? null,
  stale: null,
  freshComments: new Set(),
  fullFiles: new Set(),
};

/** The page's one store; each service is handed it, narrowed to the slice it owns. */
export const store = new Store<State>(initialState);
export const getState = () => store.get();
export const setState = (patch: StatePatch<State>) => store.set(patch);
export const useStore = <T>(select: (s: State) => T): T => useStoreSelector(store, select);
const sameItems = <T>(a: readonly T[], b: readonly T[]) =>
  a === b || (a.length === b.length && a.every((x, i) => x === b[i]));
/**
 * A list read from the store, re-rendered only when an item in it changes. Typing a comment
 * rebuilds `drafts` on each key: a read of the findings alone, say, doesn't draw again for it.
 */
export const useStoreList = <T>(select: (s: State) => T[]) => useStoreSelector(store, select, sameItems);
/** Calls `listener` after every change; the result stops it. */
export const subscribeToStore = (listener: () => void) => {
  const subscription = store.onDidChange(listener);
  return () => subscription.dispose();
};

/** Why something didn't post: `said` leads ("Not posted."), `why` follows; `signIn` offers GitHub's sign-in. */
export type NotPosted = { said: string; why: string; signIn?: boolean };

/** What the page knows of posting: what is on its way (one post at a time), and what didn't go. */
export type Post = {
  /** Why the last Submit review didn't post, until the next try. */
  notPosted: NotPosted | null;
  /** Comments wait in your pending review on GitHub: submitting again publishes them. */
  held: boolean;
  /** Comments that didn't post, by id, until they are tried again. */
  refused: Record<string, NotPosted>;
} & { sending: "review" | { comment: string } | null };
