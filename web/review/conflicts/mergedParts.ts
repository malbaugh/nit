import type { ConflictPick } from "../../platform/state";
import type { ConflictFile } from "../../platform/types";
import { isRegion, type regionsOf } from "./session";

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
