import { type FileDiffMetadata, parsePatchFiles } from "@pierre/diffs";
import { useMemo } from "react";
import type { ConflictVersion } from "../../platform/types";
import { LineCounts } from "../../ui/LineCounts";

/** A version's lines as the diff draws them; null when it has none to show. `id` says which lines they are: two with one id are drawn as one. */
export function useVersionDiff(version: ConflictVersion | null, path: string, id: string): FileDiffMetadata | null {
  return useMemo(() => {
    if (!version?.patch) return null;
    const file = parsePatchFiles(version.patch, { cacheKeyPrefix: id })[0]?.files[0];
    // git names the sides by their ids: the path is what says how to colour them.
    return file ? { ...file, name: path, prevName: undefined } : null;
  }, [version, path, id]);
}

/** How many lines a diff adds and removes. */
export function Counts({ diff }: { diff: FileDiffMetadata }) {
  const added = diff.hunks.reduce((n, h) => n + h.additionLines, 0);
  const removed = diff.hunks.reduce((n, h) => n + h.deletionLines, 0);
  return <LineCounts add={added} del={removed} className="font-mono text-caption" />;
}
