import type { FileDiffMetadata } from "@pierre/diffs";
import { basename } from "../ui/paths";

/** git's id for a file with nothing in it, however short it is written. */
const isEmptyBlob = (id: string | undefined) =>
  !!id && id.length >= 7 && "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391".startsWith(id);
const runs = (mode: string | undefined) => mode === "100755";

type Changed = Pick<
  FileDiffMetadata,
  "name" | "prevName" | "type" | "mode" | "prevMode" | "prevObjectId" | "newObjectId"
>;

export type FileFacts = {
  title: string;
  /** Its bytes changed, came or went: their sizes are worth telling. */
  isBinary: boolean;
  /** Where it was, for a file that moved or has a new name. */
  from: string | null;
  /** Whether it could be run as a program before and can now; null when that is as it was. */
  runs: { before: boolean; after: boolean } | null;
};

/** What a change with no lines to show did to its file. */
export function fileFacts(file: Changed): FileFacts {
  const from = file.prevName && file.prevName !== file.name ? file.prevName : null;
  const [before, after] = [runs(file.prevMode), runs(file.mode)];
  const mode = file.prevMode && file.mode && before !== after ? { before, after } : null;
  const base = { from, runs: mode, isBinary: false };
  if (file.type === "new" || file.type === "deleted") {
    const isNew = file.type === "new";
    if (isEmptyBlob(isNew ? file.newObjectId : file.prevObjectId))
      return { ...base, title: isNew ? "Added, with nothing in it" : "Deleted, and it had nothing in it" };
    return { ...base, isBinary: true, title: isNew ? "Binary file added" : "Binary file deleted" };
  }
  if (file.newObjectId && file.newObjectId !== file.prevObjectId)
    return { ...base, isBinary: true, title: "Binary file changed" };
  if (from)
    return {
      ...base,
      title: `${basename(from) === basename(file.name) ? "Moved" : "Renamed"}, with nothing changed inside`,
    };
  if (mode) return { ...base, title: mode.after ? "Made executable" : "No longer executable" };
  return { ...base, title: "No lines changed" };
}

/** The part of two paths that differs, between what they start and end with alike, in whole words. */
export function pathChange(from: string, to: string) {
  const most = Math.min(from.length, to.length);
  let start = 0;
  while (start < most && from[start] === to[start]) start++;
  while (start > 0 && /\w/.test(from[start - 1])) start--;
  let end = 0;
  while (end < most - start && from.at(-1 - end) === to.at(-1 - end)) end++;
  while (end > 0 && /\w/.test(from.at(-end) ?? "") && /\w/.test((from.at(-end - 1) ?? "") + (to.at(-end - 1) ?? "")))
    end--;
  const cut = (path: string) => [
    path.slice(0, start),
    path.slice(start, path.length - end),
    path.slice(path.length - end),
  ];
  return { from: cut(from), to: cut(to) };
}
