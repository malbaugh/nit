import { counted } from "~/shared/lib/words";
import type { GitHubState } from "~/shared/server/github";
import type { Stale } from "~/shared/server/types";
import type { Draft } from "~/shared/server/wire";
import { threadOf } from "~/shared/state/state";

/** What moved, in the fewest words, for the bar that says the review is out of date. */
export function changeText(c: Stale): string {
  const parts: string[] = [];
  if (c.forcePushed) parts.push("rewritten");
  else if (c.commits) parts.push(counted(c.commits, "new commit"));
  if (c.baseMoved) parts.push("base moved");
  if (c.files) parts.push("files edited");
  return parts.join(" · ");
}

/**
 * What the review is behind by, now that `change` was found. One the page's review already
 * includes (it was read after) isn't news; and what GitHub has beyond the checkout stands until a
 * refresh, whatever changes in the working tree meanwhile.
 */
export function afterChange(before: Stale | null, change: Stale, included: number | null): Stale | null {
  if (change.seen !== null && included !== null && change.seen <= included) return before;
  if (before?.seen !== null || change.seen === null) return change;
  return {
    commits: Math.max(before.commits, change.commits),
    forcePushed: before.forcePushed || change.forcePushed,
    baseMoved: before.baseMoved || change.baseMoved,
    files: before.files || change.files,
    agent: [],
    seen: null,
  };
}

/** The drafts still on their way to the server, or being typed, when a load's answer comes. */
export type DraftsAtLoad = {
  /** New or edited, not saved yet. */
  unsaved: ReadonlySet<string>;
  /** Deleted, the server not told yet. */
  deleted: ReadonlySet<string>;
  /** When the load was asked for. */
  requestedAt: number;
  /** The draft open in its editor, and the one whose suggestion is being typed into the diff. */
  editing: string | null;
  suggesting: string | null;
};

/**
 * The server's drafts merged with the page's: the newer copy of each wins. A local draft the server
 * doesn't list is kept if it is unsaved, open, or changed after the load was asked for (the answer
 * may predate its save).
 */
export function mergedDrafts(server: Draft[], local: Draft[], atLoad: DraftsAtLoad): Draft[] {
  const { unsaved, deleted, requestedAt, editing, suggesting } = atLoad;
  const listed = server.filter((d) => !deleted.has(d.id)); // deletions still in flight
  const listedById = new Map(listed.map((d) => [d.id, d]));
  const localById = new Map(local.map((d) => [d.id, d]));
  return [
    ...listed.map((d) => {
      const mine = localById.get(d.id);
      // The thread with your agent is nit's: the server's copy of it always wins.
      return mine && (unsaved.has(d.id) || mine.updatedAt > d.updatedAt) ? { ...mine, replies: d.replies } : d;
    }),
    ...local.filter(
      (d) =>
        !listedById.has(d.id) &&
        // A new comment isn't saved until it has text; while its suggestion is being typed into
        // the diff it isn't the one open either, but it's still yours.
        (unsaved.has(d.id) || d.id === editing || d.id === suggesting || d.updatedAt >= requestedAt),
    ),
  ];
}

/**
 * The server's viewed files, and the ones changed since viewed, with the marks you made or took off
 * after the load was asked for (`atRequest` is what was viewed then): the answer may predate them.
 */
export function mergedViewed(
  server: { viewed: string[]; changedSinceViewed: string[] },
  atRequest: ReadonlySet<string>,
  now: ReadonlySet<string>,
): { viewed: Set<string>; changedSinceViewed: Set<string> } {
  const viewed = new Set(server.viewed);
  const changedSinceViewed = new Set(server.changedSinceViewed);
  for (const path of now)
    if (!atRequest.has(path)) {
      viewed.add(path);
      changedSinceViewed.delete(path);
    }
  for (const path of atRequest) if (!now.has(path)) viewed.delete(path);
  return { viewed, changedSinceViewed };
}

/** What is left of `stale` once a review that includes `included` changes to the tree is on screen. */
export function afterLoad(stale: Stale | null, atRequest: Stale | null, included: number | null) {
  if (!stale || stale.seen === null || included === null) return stale;
  return stale === atRequest || stale.seen <= included ? null : stale;
}

/**
 * The comments in `after` that weren't in `before` and aren't the viewer's own: what arrived
 * while the page was open. Nothing is new against a first answer.
 */
export function newComments(before: GitHubState | null, after: GitHubState): string[] {
  if (before?.status !== "ready" || after.status !== "ready") return [];
  const known = new Set(before.threads.flatMap((t) => t.comments.map((c) => c.id)));
  return after.threads.flatMap((t) =>
    t.comments.filter((c) => !known.has(c.id) && c.author !== after.viewer).map((c) => c.id),
  );
}

/**
 * The store's change for a pushed pull-request state: the state itself, and the comments that
 * arrived marked new. Nothing else changes, so drafts being written are never touched.
 */
export function liveGitHub(
  s: { github: GitHubState | null; freshComments: Set<string> },
  github: GitHubState,
): { github: GitHubState; freshComments?: Set<string> } {
  const arrived = newComments(s.github, github);
  return arrived.length ? { github, freshComments: new Set([...s.freshComments, ...arrived]) } : { github };
}

/** The new comments left once thread `id` was looked at; null when nothing changes. */
export function afterSeeing(
  s: { github: GitHubState | null; freshComments: Set<string> },
  id: string,
): Set<string> | null {
  const thread = threadOf(s, id);
  if (!thread || !thread.comments.some((c) => s.freshComments.has(c.id))) return null;
  const fresh = new Set(s.freshComments);
  for (const c of thread.comments) fresh.delete(c.id);
  return fresh;
}
