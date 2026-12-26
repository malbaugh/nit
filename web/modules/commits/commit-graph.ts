import type { Commit, CommitFile } from "~/shared/server/types";

/**
 * One row of the graph. Lanes are counted from the left. `past` go straight by, `into` come down
 * and end at this commit, and `out` leave it for the commits it was made on.
 */
export type GraphRow = { lane: number; past: number[]; into: number[]; out: number[] };
export type Graph = { rows: GraphRow[]; lanes: number /** The lanes still open under the last row. */; open: number[] };

/**
 * Which lane each commit is on, the newest first. A commit's first parent keeps its lane, so the
 * branch's own work is one straight line and what was merged into it runs beside. Commits that
 * aren't listed are all one place, below the last row: the base.
 */
export function commitGraph(commits: readonly Pick<Commit, "sha" | "parents">[]): Graph {
  const listed = new Set(commits.map((c) => c.sha));
  /** For each lane, the commit it is on its way to. */
  const lanes: (string | null)[] = [];
  const free = () => {
    const at = lanes.indexOf(null);
    return at === -1 ? lanes.push(null) - 1 : at;
  };
  const places = (wanted: (sha: string | null) => boolean) => lanes.flatMap((to, i) => (wanted(to) ? [i] : []));
  let most = 1;
  const rows = commits.map(({ sha, parents }): GraphRow => {
    const into = places((to) => to === sha);
    const lane = into[0] ?? free();
    const past = places((to) => to !== null && to !== sha);
    for (const i of into) lanes[i] = null;
    const out = parents.map((parent, i) => {
      const to = listed.has(parent) ? parent : "base";
      // The first parent always goes on in its own lane, though another may be on its way there too.
      const going = i === 0 ? -1 : lanes.indexOf(to);
      if (going !== -1) return going;
      const at = i === 0 ? lane : free();
      lanes[at] = to;
      return at;
    });
    most = Math.max(most, lane + 1, lanes.length);
    return { lane, past, into, out: [...new Set(out)] };
  });
  return { rows, lanes: most, open: places((to) => to !== null) };
}

/** Changed lines after which a file isn't drawn inside its commit. */
export const TOO_LONG = 3000;
/** How many changed lines a commit shows before you ask for more. */
const READABLE = 400;

/** The files that are open when a commit is: from the first, as many as can be read without a wait. */
export function openAtFirst(files: readonly CommitFile[]): Set<string> {
  const open = new Set<string>();
  let lines = 0;
  for (const f of files) {
    lines += f.add + f.del;
    if (lines > READABLE) break;
    open.add(f.path);
  }
  return open;
}
