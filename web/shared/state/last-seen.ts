import type { LoadStep } from "../lib/work";
import type { GitHubState, MergeCheck, Side } from "../server/types";

/** A file of the review, a line of it (0 for none), and whether it is shown whole. */
export type PlaceInReview = { path: string; line: number; side: Side; isWhole: boolean };

/**
 * What the window showed when you last left the review: its names and counts, and the pull
 * request. The next load of it draws them at once instead of empty places that fill in one by one.
 * Every one is read again from nit right after, and what changed is corrected.
 */
export type LastSeen = {
  branch: string;
  base: string;
  files: number;
  commits: number | null;
  pending: number;
  github: GitHubState | null;
  /** How the base stood against it. */
  merge: MergeCheck | null;
};

type Kept = { at: number; seen: LastSeen };

const PREFIX = "nit.seen:";
/** Longer than this and too much of it is wrong: the review loads as it does the first time. */
const KEPT_FOR_MS = 24 * 60 * 60 * 1000;
/** The reviews kept, the latest left first: browser storage is small, and a pull request can be long. */
const KEPT_REVIEWS = 12;

function parsed(value: string | null): Kept | null {
  try {
    const kept = JSON.parse(value ?? "null") as Partial<Kept> | null;
    return kept?.seen && typeof kept.at === "number" ? (kept as Kept) : null;
  } catch {
    return null; // something else wrote there
  }
}

/** What was kept of the review at `path`, unless it is too old to draw from. */
export function readSeen(storage: Storage, path: string, now = Date.now()): LastSeen | null {
  const kept = parsed(storage.getItem(PREFIX + path));
  return kept && now - kept.at < KEPT_FOR_MS ? kept.seen : null;
}

/** Keeps `seen` for the review at `path`, and lets go of the ones left longest ago. */
export function keepSeen(storage: Storage, path: string, seen: LastSeen, now = Date.now()) {
  const others = Array.from({ length: storage.length }, (_, i) => storage.key(i) ?? "")
    .filter((key) => key.startsWith(PREFIX) && key !== PREFIX + path)
    .map((key) => ({ key, at: parsed(storage.getItem(key))?.at ?? 0 }))
    .toSorted((a, b) => b.at - a.at);
  for (const [i, { key, at }] of others.entries())
    if (i >= KEPT_REVIEWS - 1 || now - at >= KEPT_FOR_MS) storage.removeItem(key);
  storage.setItem(PREFIX + path, JSON.stringify({ at: now, seen } satisfies Kept));
}

function read(): LastSeen | null {
  try {
    return readSeen(localStorage, location.pathname);
  } catch {
    return null; // no storage: the page loads as the first time
  }
}

export const lastSeen = read();

export function rememberSeen(seen: LastSeen) {
  try {
    keepSeen(localStorage, location.pathname, seen);
  } catch {
    // Too big to keep, or no storage: the next load starts from empty places.
  }
}

const inAddress = (name: string) =>
  typeof location === "undefined" ? null : new URLSearchParams(location.search).get(name);

/** The panel in the page's address, so the first frame already has it open; and Settings' page there. */
export const panelInAddress = () => inAddress("panel");
export const settingsPageInAddress = () => inAddress("page");

/** The search in the page's address, so the first frame already shows its pane. */
export const searchInAddress = () => {
  const query = inAddress("search");
  return query === null
    ? null
    : { query, regex: inAddress("regex") !== null, caseSensitive: inAddress("case") !== null };
};

/** Whether the address leads to a review's code and asks for nothing focus mode puts away. index.html reads it too. */
export const isCodeInAddress = () =>
  typeof location !== "undefined" &&
  location.pathname.startsWith("/r/") &&
  [null, "settings"].includes(panelInAddress()) &&
  searchInAddress() === null;

/** The place in the page's address, so the review's first draw is of that one. */
export function placeInAddress(): PlaceInReview | null {
  const path = inAddress("file");
  return path === null
    ? null
    : {
        path,
        line: Number(inAddress("line")) || 0,
        side: inAddress("side") === "old" ? "deletions" : "additions",
        isWhole: inAddress("whole") !== null,
      };
}

/**
 * The steps a review was opened with, handed to its own page. A review is a page of its own, so the
 * loader you watched is gone when it loads: the page draws the same steps again, where they were,
 * and goes on from them. index.html reads them too, before any script of the page has come.
 */
type Opened = { path: string; steps: LoadStep[] };

const KEY = "nit.opened";

const doneOf = (steps: LoadStep[]) => steps.filter((s) => s.done).map((s) => ({ ...s, startedAt: 0 }));

/** Goes to the review `id`, with the steps it took to open it. `location.replace` for a page that only led there. */
export function goToReview(id: string, steps: LoadStep[], go: (path: string) => void, at = "") {
  const path = `/r/${id}/`;
  try {
    sessionStorage.setItem(KEY, JSON.stringify({ path, steps: doneOf(steps) } satisfies Opened));
  } catch {
    // No storage: the page's loader starts from its own first step.
  }
  go(`${path}${at}`);
}

/** The steps this page was handed, once: a reload has a wait of its own. */
export function takeOpened(storage: Storage, path: string): LoadStep[] {
  const kept = storage.getItem(KEY);
  storage.removeItem(KEY);
  try {
    const opened = JSON.parse(kept ?? "null") as Opened | null;
    return opened?.path === path ? opened.steps : [];
  } catch {
    return []; // something else wrote there
  }
}

export const openedWith = (() => {
  try {
    return takeOpened(sessionStorage, location.pathname);
  } catch {
    return []; // no storage, or no page (a test)
  }
})();
