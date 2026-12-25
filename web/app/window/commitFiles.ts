import type { CommitFile } from "../../platform/types";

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
