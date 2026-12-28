import { ago } from "~/shared/lib/date";
import type { LineAuthors, LineCommit, LineRun } from "~/shared/server/repo";
import type { Side } from "~/shared/server/wire";
import type { Who } from "~/shared/state/state";

/**
 * Who last changed each line of a file (`/api/people/lines`), as People and the diff read it:
 * the author of a line, each person's share of the lines on screen, the words after a line, and
 * the @-names of the people you picked. Nothing here reads the page.
 */

/** How many people can be picked at once: each has a colour of its own in the diff. */
export const MOST_PICKED = 6;

/** A line's author: who and the commit, or that it isn't committed yet. */
export type LineAuthorOf = { person: number; commit: LineCommit } | { uncommitted: true };

/** The run a line is in, by halving: a file of 100,000 lines has thousands of runs. */
function runOf(runs: readonly LineRun[], line: number): LineRun | null {
  let [lo, hi] = [0, runs.length];
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (runs[mid].line + runs[mid].lines <= line) lo = mid + 1;
    else hi = mid;
  }
  const run = runs[lo];
  return run && run.line <= line ? run : null;
}

/** Who last changed a line: on the new side as the checkout has it, on the old side as the base had it. */
export function authorOf(authors: LineAuthors, side: Side, line: number): LineAuthorOf | null {
  const run = runOf(side === "additions" ? authors.new : authors.old, line);
  if (!run) return null;
  if (run.commit === null) return { uncommitted: true };
  const commit = authors.commits[run.commit];
  return commit ? { person: commit.person, commit } : null;
}

/** The person as People and the copied @-names know them. */
export const whoOf = (p: { name: string; handle: string | null; email: string | null }): Who => ({
  name: p.name,
  handle: p.handle,
  email: p.email,
});

const lower = (s: string | null | undefined) => s?.trim().toLowerCase() || null;

/** One person, by their login, an email or their name: lists read from git and from CODEOWNERS meet here. */
export function isSamePerson(a: Who, b: Who) {
  const [ah, bh, ae, be] = [lower(a.handle), lower(b.handle), lower(a.email), lower(b.email)];
  if (ah && bh) return ah === bh;
  if (ae && be && ae === be) return true;
  return lower(a.name) === lower(b.name);
}

/** Where a person is among those picked, or -1: their colour in the diff. */
export const pickedAt = (picked: readonly Who[], who: Who) => picked.findIndex((p) => isSamePerson(p, who));

/** Picks a person, or lets them go when they are picked. The oldest goes past [`MOST_PICKED`]. */
export function toggled(picked: readonly Who[], who: Who): Who[] {
  const at = pickedAt(picked, who);
  if (at >= 0) return picked.filter((_, i) => i !== at);
  return [...picked, who].slice(-MOST_PICKED);
}

/** How many of the lines on screen each person last changed, the most first, and how many aren't committed. */
export function linesByPerson(
  authors: LineAuthors,
  rows: readonly { side: Side; line: number }[],
): { people: { person: number; lines: number }[]; uncommitted: number; lines: number } {
  const counts = new Map<number, number>();
  let uncommitted = 0;
  let lines = 0;
  for (const row of rows) {
    const of = authorOf(authors, row.side, row.line);
    if (!of) continue;
    lines++;
    if ("uncommitted" in of) uncommitted++;
    else counts.set(of.person, (counts.get(of.person) ?? 0) + 1);
  }
  const people = [...counts]
    .map(([person, n]) => ({ person, lines: n }))
    .sort((a, b) => b.lines - a.lines || authors.people[a.person].name.localeCompare(authors.people[b.person].name));
  return { people, uncommitted, lines };
}

/** What a line says after its code: "Ada · 3d ago", or that it isn't committed. */
export function blameLabel(authors: LineAuthors, of: LineAuthorOf, when = ago): string {
  if ("uncommitted" in of) return "Not committed yet";
  const person = authors.people[of.person];
  const name = person.role === "you" ? "You" : person.name;
  return `${name} · ${when(of.commit.at)}`;
}

/** The people picked as a review request names them: their @login, else their name. */
export function mentions(picked: readonly Who[]) {
  return picked.map((p) => p.handle ?? p.name).join(" ");
}
