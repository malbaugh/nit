import { basename, dirname } from "../ui/paths";

const MOST = 6;

/** How many folders two paths have in common: a moved file keeps most of them. */
function shared(a: string, b: string) {
  const [x, y] = [dirname(a).split("/").filter(Boolean), dirname(b).split("/").filter(Boolean)];
  return x.filter((part) => y.includes(part)).length;
}

const stem = (path: string) => basename(path).replace(/\..*$/, "").toLowerCase();

/**
 * Where a file that isn't there may have gone: the files with its name, the likeliest folder
 * first, then those with the name and another extension.
 */
export function namesakes(path: string, all: readonly string[]) {
  const name = basename(path);
  return all
    .filter((p) => p !== path && stem(p) === stem(path))
    .sort(
      (a, b) =>
        Number(basename(b) === name) - Number(basename(a) === name) ||
        shared(path, b) - shared(path, a) ||
        a.localeCompare(b),
    )
    .slice(0, MOST);
}
