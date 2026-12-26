import type { ConflictFile, Conflicts } from "~/shared/server/nit";
import type { ConflictSide } from "~/shared/server/repo";
import type { ConflictPick } from "~/shared/state/state";
import { isRegion, type regionsOf } from "./session";

/** The two sides of a conflict in words and colours: git's own names mislead. */

export type Operation = NonNullable<Conflicts["operation"]>;

export const nameOf = (side: ConflictSide) => side.name || side.commit;
export const RULE: Record<string, string> = {
  same: "both sides made the same change",
  reformat: "one side only moved space; the other side's change is kept",
  apart: "the sides changed different tokens; both changes are applied",
  entries: "each side added or changed different entries; both are kept, by key",
};
export const HOW: Record<ConflictPick["how"], (op: Operation, pick: ConflictPick) => string> = {
  rule: (_, pick) => pick.rule ?? "rule",
  ours: (op) => nameOf(op.ours),
  theirs: (op) => nameOf(op.theirs),
  "ours-theirs": () => "both",
  "theirs-ours": () => "both",
  edited: () => "edited",
};
/** Each side in plain words. Git's own names mislead: in a rebase "ours" is not your work. */
export const SIDE = { ours: "Current", theirs: "Incoming" };
const ABOUT: Record<Operation["kind"], { ours: string; theirs: string }> = {
  merge: { ours: "the branch you are on", theirs: "the branch being merged in" },
  rebase: { ours: "the branch you are rebasing onto", theirs: "the commit being replayed onto it" },
  "cherry-pick": { ours: "the branch you are on", theirs: "the commit being picked" },
  revert: { ours: "the branch you are on", theirs: "the file before the reverted commit" },
};
export const about = (op: Operation, side: "ours" | "theirs") =>
  `${SIDE[side]}: ${ABOUT[op.kind][side]}. Git calls it "${side}".`;
export const TINT = {
  ours: "text-blue-ink inset-ring inset-ring-blue/45",
  theirs: "text-orange-ink inset-ring inset-ring-orange/45",
};

export type Region = ReturnType<typeof regionsOf>[number];

/** Lines both sides have, or a conflict (`region`, the `at`th), from line `start` of the result. */
type Part =
  | { id: string; start: number; region?: undefined; text: string; isFirst: boolean; isLast: boolean }
  | { id: string; start: number; region: Region; at: number };

const lineCount = (text: string) => (text ? text.split("\n").length - (text.endsWith("\n") ? 1 : 0) : 0);

/** The file as it will be, in order, each part numbered from its line there: an open conflict counts as its first side. */
export function mergedParts(chunks: NonNullable<ConflictFile["chunks"]>, picks: readonly (ConflictPick | null)[]) {
  const parts: Part[] = [];
  let line = 1;
  let at = 0;
  for (const [i, chunk] of chunks.entries()) {
    if (isRegion(chunk)) {
      parts.push({ id: `conflict:${at}`, start: line, region: chunk, at });
      line += lineCount(picks[at]?.text ?? chunk.ours);
      at++;
    } else {
      parts.push({
        id: `same:${i}`,
        start: line,
        text: chunk.same,
        isFirst: i === 0,
        isLast: i === chunks.length - 1,
      });
      line += lineCount(chunk.same);
    }
  }
  return { parts, lines: line };
}
