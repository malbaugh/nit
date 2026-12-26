import type { FileDiffMetadata } from "@pierre/diffs";
import { changedLines, diffLineAt, holdsLine } from "~/modules/review/lines";
import type { SearchMatch } from "~/shared/server/code";
import type { RemovedMatch } from "~/shared/server/nit";

/** One line a search found: as it is on disk, or as it was before the change removed it. */
export type Found = {
  path: string;
  line: number;
  text: string;
  ranges: SearchMatch["ranges"];
  /** What the review did to the line, when it did anything. */
  change?: "added" | "removed";
};
export type FoundFile = { path: string; isChanged: boolean; list: Found[] };

/** What the search asked of the base, once for every page of what is on disk. */
export type Page = { matches: SearchMatch[]; removed?: RemovedMatch[] };

/**
 * The lines found, by file, in the order the search ranked the files: each file's from its top, with
 * a line the change removed where it stood. A file only its removed lines were found in comes first.
 * It stays there, whatever a later page finds in it, so the rows you are reading never move.
 */
export function foundFiles(pages: readonly Page[], files: readonly FileDiffMetadata[]): FoundFile[] {
  const byName = new Map(files.map((f) => [f.name, f]));
  const byOldName = new Map(files.map((f) => [f.prevName ?? f.name, f]));
  const removed = Map.groupBy(
    pages[0]?.removed ?? [],
    (m) => (byOldName.get(m.path) ?? byName.get(m.path))?.name ?? null,
  );
  const goneIn = (path: string): Found[] =>
    (removed.get(path) ?? []).map(({ line, text, ranges }) => ({ path, line, text, ranges, change: "removed" }));
  const first = new Set(pages[0]?.matches.map((m) => m.path));
  const found = [
    ...Map.groupBy(
      pages.flatMap((p) => p.matches),
      (m) => m.path,
    ),
  ];
  const onlyRemoved = [...removed.keys()].filter((path) => path !== null && !first.has(path)) as string[];
  return [
    ...onlyRemoved.map((path) => ({ path, isChanged: true, list: goneIn(path) })),
    ...found.map(([path, matches]) => {
      const file = byName.get(path);
      if (!file) return { path, isChanged: false, list: matches.toSorted((a, b) => a.line - b.line) };
      const { added } = changedLines(file);
      const now = matches.map((m): Found => (holdsLine(added, m.line) ? { ...m, change: "added" } : m));
      const gone = first.has(path) ? goneIn(path) : [];
      // A removed line's number is the old file's: it goes where it stood, above what came in its place.
      const at = (m: Found) =>
        m.change === "removed" ? (diffLineAt(file, { side: "deletions", line: m.line })?.new ?? m.line) - 0.5 : m.line;
      return { path, isChanged: true, list: [...gone, ...now].toSorted((a, b) => at(a) - at(b)) };
    }),
  ];
}

/** What the search in the left pane lets the rest of the page do while it is drawn: put the cursor in its field. */
export const search: { focus: (() => void) | null } = { focus: null };
