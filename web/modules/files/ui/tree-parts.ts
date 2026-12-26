import type { useFileTree } from "@pierre/trees/react";
import { useEffect } from "react";
import { scheduleAtNextFrame } from "~/shared/lib/async";
import { tree } from "../reveal";
import { ROW, TREE_CSS } from "../tree-look";

// What the changed files' tree and every file's tree share. They differ in what a pick opens, the
// marks on their rows, and whether a reveal may pick a row.

type TreeModel = ReturnType<typeof useFileTree>["model"];

/** Both trees' options: their own filter box, folders kept in view, nit's rows and icons. */
export const TREE_OPTIONS = {
  search: true, // the tree's own filter box: type, ↑↓ through matches, Enter opens, Esc clears
  fileTreeSearchMode: "hide-non-matches",
  flattenEmptyDirectories: true,
  stickyFolders: true, // a long tree keeps the folders above the top row in view
  itemHeight: ROW,
  // The first render fills the window: read when the options are spread into a new tree.
  get initialVisibleRowCount() {
    return Math.ceil(window.innerHeight / ROW);
  },
  unsafeCSS: TREE_CSS,
  icons: { set: "complete", colored: true },
} as const;

/** Every folder above these files, deepest first. */
export function foldersOf(paths: readonly string[]) {
  const folders = new Set<string>();
  for (const path of paths) {
    // From the file up: a folder that is in already has the ones above it in too.
    for (let at = path.lastIndexOf("/"); at > 0; at = path.lastIndexOf("/", at - 1)) {
      const folder = path.slice(0, at);
      if (folders.has(folder)) break;
      folders.add(folder);
    }
  }
  return [...folders].sort((a, b) => b.length - a.length);
}

/** A folder's row, by its path with the slash or without (one flattened into its parent has none). */
export function folderItem(model: TreeModel, folder: string) {
  const item = model.getItem(`${folder}/`) ?? model.getItem(folder);
  return item && "expand" in item ? item : null;
}

/** Picks the file you are on, and only it: a click on a folder folds it, and picks it too. */
export function pickOnly(model: TreeModel, file: string | undefined) {
  if (file) model.getItem(file)?.select();
  for (const path of model.getSelectedPaths()) if (path !== file) model.getItem(path)?.deselect();
}

/**
 * After a pick opened a file: hand the keyboard back to the review, or nit's single-letter keys go
 * to the tree's type-to-find. A pick from the filter box closes it first (closing focuses the tree).
 */
export function letGoOfTree(model: TreeModel) {
  if (model.isSearchOpen()) model.closeSearch();
  scheduleAtNextFrame(() => {
    if (document.activeElement?.tagName === "FILE-TREE-CONTAINER") (document.activeElement as HTMLElement).blur();
  });
}

/**
 * Lets the rest of the page open the tree's filter, show a file in it and fold every folder,
 * while this tree is drawn. `canPick` says whether showing a file may pick its row.
 */
export function useTreeHandle(
  model: TreeModel,
  paths: readonly string[],
  { canPick = () => true }: { canPick?: () => boolean } = {},
) {
  // biome-ignore lint/correctness/useExhaustiveDependencies: canPick is read when a file is shown
  useEffect(() => {
    tree.openSearch = () => model.openSearch();
    tree.reveal = (path) => {
      if (!model.getItem(path)) return false;
      if (model.isSearchOpen() || model.getSearchValue()) model.closeSearch();
      const parts = path.split("/");
      for (let i = 1; i < parts.length; i++) folderItem(model, parts.slice(0, i).join("/"))?.expand();
      if (canPick()) pickOnly(model, path);
      model.focusPath(path);
      model.scrollToPath(path, { focus: false, offset: "center" });
      return true;
    };
    tree.fold = (open) => {
      // Deepest first, so a folder closes (or opens) with the ones inside it already set.
      for (const folder of foldersOf(paths)) {
        const item = folderItem(model, folder);
        if (item) open ? item.expand() : item.collapse();
      }
    };
    return () => {
      tree.openSearch = null;
      tree.reveal = null;
      tree.fold = null;
    };
  }, [model, paths]);
}
