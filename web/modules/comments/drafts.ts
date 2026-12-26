import { fileIndexOf } from "~/modules/review/patch-files";
import { oncePer } from "~/shared/lib/memo";
import type { Draft } from "~/shared/server/wire";
import type { State } from "~/shared/state/state";

/** It says something: words, or a suggestion (an empty one deletes the lines). */
export const hasContent = (d: Draft) => d.body.trim() !== "" || d.suggestion !== null;

/** Your own comment with something in it: what a review posts. A finding of the co-review's isn't yours until accepted. */
export const isYours = (d: Draft) => !d.proposal && hasContent(d);

/** The lines a comment is on: "4" or "4–6". */
export const linesOf = (d: Pick<Draft, "start" | "end">) => (d.start === d.end ? `${d.end}` : `${d.start}–${d.end}`);

/** Where a comment stands in its file: "File", "Line 4" or "Lines 4–6". */
export const placeOf = (d: Pick<Draft, "start" | "end">) =>
  d.start === 0 ? "File" : d.start === d.end ? `Line ${d.end}` : `Lines ${linesOf(d)}`;

/** How many drafts each file has. */
export const draftCountsOf = oncePer((drafts: State["drafts"]) => {
  const counts = new Map<string, number>();
  for (const d of drafts) counts.set(d.path, (counts.get(d.path) ?? 0) + 1);
  return counts;
});

type Tally = { comments: number; findings: number };
const NONE: Tally = { comments: 0, findings: 0 };
const talliesOf = oncePer((drafts: State["drafts"]) => {
  const tallies = new Map<string, Tally>();
  for (const d of drafts) {
    const tally = tallies.get(d.path) ?? { ...NONE };
    if (!d.proposal) tally.comments++;
    if (isWaiting(d)) tally.findings++;
    tallies.set(d.path, tally);
  }
  return tallies;
});

/** The file at `path`'s comments (not the co-review's findings) and the findings still waiting for your answer. */
export const draftTallyAt = (drafts: State["drafts"], path: string): Tally => talliesOf(drafts).get(path) ?? NONE;

/** Drafts in review order: by file position, then line. */
export function orderDrafts(s: Pick<State, "drafts" | "files">) {
  const position = (path: string) => {
    const index = fileIndexOf(s.files, path);
    return index === -1 ? Number.POSITIVE_INFINITY : index;
  };
  return [...s.drafts].sort((a, b) => position(a.path) - position(b.path) || a.start - b.start);
}

/** The comments ] and [ go through: a dismissed finding is folded away, and the walk passes it. */
export const isGoneTo = (d: Draft) => !d.proposal?.dismissed;

/** Whether ] and [ have a comment to go to (they are off without one). */
export const hasDraftToGoTo = (s: Pick<State, "drafts">) => s.drafts.some(isGoneTo);

/** A finding the co-review proposed that still waits for your answer: not accepted, not dismissed. */
export const isWaiting = (d: Draft) => !!d.proposal && !d.proposal.dismissed;

/**
 * The findings that wait for your answer, in the order to go through them: what matters most
 * first, the confirmed before the unverified, then as the files and their lines run.
 */
export function orderFindings(s: Pick<State, "drafts" | "files">) {
  const rank = (d: Draft) =>
    (d.proposal?.severity === "important" ? 0 : 2) + (d.proposal?.verdict === "PLAUSIBLE" ? 1 : 0);
  // The sort is stable: within a rank, the order of the files stays.
  return orderDrafts(s)
    .filter(isWaiting)
    .sort((a, b) => rank(a) - rank(b));
}
