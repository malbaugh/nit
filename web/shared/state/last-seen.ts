import { useSuspenseQuery } from "@tanstack/react-query";
import { type Kept, keepInSession, readSession, tabStorage } from "../lib/storage";
import type { LoadStep } from "../lib/work";
import type { GitHubState } from "../server/github";
import type { MergeCheck } from "../server/nit";
import { keptQuery } from "../server/query";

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

type Stamped = { at: number; seen: LastSeen };

const PREFIX = "nit.seen:";
/** Longer than this and too much of it is wrong: the review loads as it does the first time. */
const KEPT_FOR_MS = 24 * 60 * 60 * 1000;
/** The reviews kept, the latest left first: the rest would only be read to be thrown away. */
const KEPT_REVIEWS = 12;

function parsed(value: string | null): Stamped | null {
  try {
    const stamped = JSON.parse(value ?? "null") as Partial<Stamped> | null;
    return stamped?.seen && typeof stamped.at === "number" ? (stamped as Stamped) : null;
  } catch {
    return null; // something else wrote there
  }
}

/** What was kept of the review at `path`, unless it is too old to draw from. */
export function readSeen(storage: Pick<Kept, "read">, path: string, now = Date.now()): LastSeen | null {
  const stamped = parsed(storage.read(PREFIX + path));
  return stamped && now - stamped.at < KEPT_FOR_MS ? stamped.seen : null;
}

/** Keeps `seen` for the review at `path`, and lets go of the ones left longest ago. */
export function keepSeen(storage: Kept, path: string, seen: LastSeen, now = Date.now()) {
  const others = storage
    .keys()
    .filter((key) => key.startsWith(PREFIX) && key !== PREFIX + path)
    .map((key) => ({ key, at: parsed(storage.read(key))?.at ?? 0 }))
    .toSorted((a, b) => b.at - a.at);
  for (const [i, { key, at }] of others.entries())
    if (i >= KEPT_REVIEWS - 1 || now - at >= KEPT_FOR_MS) storage.keep(key, null);
  storage.keep(PREFIX + path, JSON.stringify({ at: now, seen } satisfies Stamped));
}

// One function for every read, so the query works it out once for each one who asks.
const seenHere = (kept: Kept) => readSeen(kept, location.pathname);

/** What was kept of this page's review, read from what the root route loaded (router.tsx). */
export function useLastSeen(): LastSeen | null {
  return useSuspenseQuery({ ...keptQuery, select: seenHere }).data;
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
  // Not kept: the page's loader starts from its own first step.
  keepInSession(KEY, JSON.stringify({ path, steps: doneOf(steps) } satisfies Opened));
  go(`${path}${at}`);
}

/** The steps this page was handed, once: a reload has a wait of its own. */
export function takeOpened(
  path: string,
  session: () => Pick<Storage, "getItem" | "setItem" | "removeItem"> = tabStorage,
) {
  const handed = readSession(KEY, session);
  keepInSession(KEY, null, session);
  try {
    const opened = JSON.parse(handed ?? "null") as Opened | null;
    return opened?.path === path ? opened.steps : [];
  } catch {
    return []; // something else wrote there
  }
}

export const openedWith: LoadStep[] = typeof location === "undefined" ? [] : takeOpened(location.pathname);
