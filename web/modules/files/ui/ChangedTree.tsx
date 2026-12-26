import type { FileDiffMetadata } from "@pierre/diffs";
import { type FileTreeRowDecoration, type GitStatus, preparePresortedFileTreeInput } from "@pierre/trees";
import { FileTree, useFileTree, useFileTreeSearch } from "@pierre/trees/react";
import { detectPlatform } from "@tanstack/react-hotkeys";
import { useQueries } from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { newsPaths } from "~/modules/ai/agent-news";
import { IDraftsService, isWaiting } from "~/modules/comments/drafts-service";
import { isLockfile, packageCounts } from "~/modules/diff/ui/LockfileChanges";
import { stats } from "~/modules/review/lines";
import { INavigationService } from "~/modules/review/navigation-service";
import { currentFileOf, IReviewService } from "~/modules/review/review-service";
import { IViewedService, listedOf } from "~/modules/review/viewed-service";
import { scheduleAtNextFrame } from "~/shared/lib/async";
import { api } from "~/shared/server/api";
import { lockfileQuery, mergeCheck, queryClient, ratingNow, useMergeCheck, useRating } from "~/shared/server/query";
import type { LockfileChanges } from "~/shared/server/types";
import { fileLink, hostName } from "~/shared/services/host-links";
import { IClipboardService, INotificationService } from "~/shared/services/notification-service";
import type { ServiceAccessor } from "~/shared/state/service";
import { useService, useServices, useStoreSelector } from "~/shared/state/service";
import { getState, type State, setState, store, useStore, useStoreList } from "~/shared/state/state";
import { count, shortCount } from "~/ui/files";
import { ChatPlusIn, CheckCircle, Copy, FolderOpen, Link, OpenNewWindow, Page } from "~/ui/icons";
import { type MenuItem, RightClick } from "~/ui/Menu";
import { tree } from "../reveal";
import { ROW, STATUS_NAMES, TREE_CSS, withTools } from "../tree-look";

const STATUS: Record<FileDiffMetadata["type"], GitStatus> = {
  new: "added",
  deleted: "deleted",
  change: "modified",
  "rename-pure": "renamed",
  "rename-changed": "renamed",
};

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
export function folderItem(model: ReturnType<typeof useFileTree>["model"], folder: string) {
  const item = model.getItem(`${folder}/`) ?? model.getItem(folder);
  return item && "expand" in item ? item : null;
}

/** Picks the file you are on, and only it: a click on a folder folds it, and picks it too. */
export function pickOnly(model: ReturnType<typeof useFileTree>["model"], file: string | undefined) {
  if (file) model.getItem(file)?.select();
  for (const path of model.getSelectedPaths()) if (path !== file) model.getItem(path)?.deselect();
}

export const statusOf = (files: FileDiffMetadata[]) => files.map((f) => ({ path: f.name, status: STATUS[f.type] }));

const widths = new WeakMap<FileDiffMetadata[], { add: number; del: number }>();
/** How many characters the counts of these files take, so the rows' line up in two columns. */
export function countWidths(files: FileDiffMetadata[]) {
  const known = widths.get(files);
  if (known) return known;
  // Each count once: thousands of files share a few hundred of them.
  const [adds, dels] = [new Set<number>(), new Set<number>()];
  for (const file of files) {
    const { add, del } = stats(file);
    adds.add(add);
    dels.add(del);
  }
  const widest = (counts: Set<number>) => {
    let most = 0;
    for (const n of counts) if (n) most = Math.max(most, shortCount(n).length + 1);
    return most;
  };
  const width = { add: widest(adds), del: widest(dels) };
  widths.set(files, width);
  return width;
}

const byName = new WeakMap<FileDiffMetadata[], Map<string, FileDiffMetadata>>();
/** The file at `path`, found by name: each row the tree draws asks for one. */
function fileAt(files: FileDiffMetadata[], path: string) {
  let named = byName.get(files);
  if (!named) {
    named = new Map(files.map((f) => [f.name, f]));
    byName.set(files, named);
  }
  return named.get(path);
}

/**
 * Whether the tree would draw these the same: a file whose text came in is a new object with the
 * name, type and counts it had, and one comes with each file you open. Asked on every change of
 * state, so the answer for a list is kept.
 */
function isSameToTree(a: FileDiffMetadata[], b: FileDiffMetadata[]) {
  if (a === b || drawnAs.get(b) === a) return true;
  if (a.length !== b.length) return false;
  const isSame = a.every((x, i) => {
    const y = b[i];
    if (x === y) return true;
    if (x.name !== y.name || x.type !== y.type) return false;
    const [was, now] = [stats(x), stats(y)];
    return was.add === now.add && was.del === now.del;
  });
  if (isSame) drawnAs.set(b, a);
  return isSame;
}
/** A list of files, and the earlier one the tree draws it as. */
const drawnAs = new WeakMap<FileDiffMetadata[], FileDiffMetadata[]>();

/** Draft count, then +/−; a viewed file shows a check and greys its counts. Reads the live store. */
function decoration({ item }: { item: { path: string; kind: string } }): FileTreeRowDecoration | null {
  if (item.kind !== "file") return null;
  const s = getState();
  const file = fileAt(s.files, item.path);
  if (!file) return null;
  const { add, del } = stats(file);
  const viewed = s.viewed.has(item.path);
  const here = s.drafts.filter((d) => d.path === item.path);
  const drafts = here.filter((d) => !d.proposal).length;
  // The co-review's findings that still wait for your answer, apart from your own comments.
  const findings = here.filter(isWaiting).length;
  const merge = mergeCheck(s);
  const conflict = merge?.conflicts?.some((c) => c.path === item.path);
  // What the rating found here: places outside the change it reaches, code no test uses, a
  // migration dated too early. Orange, like the rating's risk row.
  const rating = ratingNow(s);
  const risk = rating?.atRisk?.find((r) => r.path === item.path);
  // The last co-review read it: a small accent mark before the counts, what it checked in the
  // title. One it should have read and didn't say it did gets a hollow mark instead.
  const read = s.data?.coreview?.covered.find((c) => c.path === item.path);
  const unread = !!s.data?.coreview?.unread.includes(item.path);
  // Your coding agent changed it, and you haven't looked at that yet. It outranks AI's read mark.
  const news = newsPaths(s).includes(item.path);
  const changedByAgent = news ? "Your agent changed it · " : "";
  // Viewed is the one thing to see at a glance: a check replaces the counts, and the name steps back.
  const aiRead = read ? ` · AI read it: ${read.note}` : "";
  if (viewed)
    return {
      icon: { name: "nit-viewed", width: 14, height: 14 },
      title: `${changedByAgent}Viewed · +${add} −${del}${aiRead}`,
    };
  // Viewed once, changed since: a hollow mark says "look again".
  if (s.changedSinceViewed.has(item.path))
    return {
      icon: { name: "nit-changed", width: 14, height: 14 },
      title: `${changedByAgent}Changed since you viewed it · +${add} −${del}${aiRead}`,
    };
  const width = countWidths(s.files);
  const packages = packagesOf(s.rev, file);
  const parts = [
    ...(news ? [{ text: "●  ", color: "var(--accent)" }] : []),
    ...(conflict ? [{ text: "!  ", color: "var(--red)" }] : []),
    ...(findings
      ? [{ text: `✦${findings}  `, color: "var(--accent-ink)" }]
      : unread
        ? [{ text: "○  ", color: "var(--orange)" }]
        : read && !news
          ? [{ text: "•  ", color: "var(--accent-ink)" }]
          : []),
    ...(drafts ? [{ text: `${drafts}  `, color: "var(--orange)" }] : []),
    ...(risk?.backdated ? [{ text: "!  ", color: "var(--orange)" }] : []),
    // One mark: what it reaches outside the change, else that no test covers it. The title says both.
    ...(risk?.uses
      ? [{ text: `↗${risk.uses}  `, color: "var(--orange)" }]
      : risk?.untested
        ? [{ text: "◌  ", color: "var(--orange)" }]
        : []),
    ...(packages ? packageParts(packages, width) : lineParts(add, del, width)),
  ];
  const title = [
    news ? "Your agent changed it" : "",
    conflict ? `Would conflict with ${merge?.base}` : "",
    findings ? `${findings} ${findings === 1 ? "finding" : "findings"} to answer` : "",
    drafts ? `${drafts} pending ${drafts === 1 ? "comment" : "comments"}` : "",
    risk?.backdated ? "Migration dated before the base's newest" : "",
    risk?.uses ? `Reaches ${risk.uses} ${risk.uses === 1 ? "place" : "places"} outside the change` : "",
    risk?.untested
      ? `${risk.untested} changed ${risk.untested === 1 ? "declaration" : "declarations"} no test uses`
      : "",
    packages ? `Packages: ${packageCounts(packages)}` : "",
    add || del ? `+${count(add)} −${count(del)}${packages ? " lines" : ""}` : "",
    read ? `AI read it: ${read.note}` : unread ? "AI didn't say it read it" : "",
  ]
    .filter(Boolean)
    .join(" · ");
  return { text: parts.map((p) => p.text).join(""), parts, title };
}

/** A lockfile's packages, once read and if any changed; its rows show them in place of its line counts. */
function packagesOf(rev: string, file: FileDiffMetadata) {
  if (!isLockfile(file.name)) return null;
  const changes = queryClient.getQueryData(lockfileQuery(rev, file.name, file.prevName).queryKey);
  return changes && (changes.added.length || changes.removed.length || changes.updated.length) ? changes : null;
}

type Widths = { add: number; del: number };

function lineParts(add: number, del: number, width: Widths) {
  return [
    { text: (add ? `+${shortCount(add)}` : "").padStart(width.add), color: "var(--count-add)" },
    ...(width.add && width.del ? [{ text: " " }] : []),
    { text: (del ? `−${shortCount(del)}` : "").padStart(width.del), color: "var(--count-del)" },
  ];
}

/** Packages added, updated and removed, in the room the line counts take: "+3 ~1 −1". */
function packageParts({ added, updated, removed }: LockfileChanges, width: Widths) {
  const parts = [
    { text: added.length ? `+${shortCount(added.length)}` : "", color: "var(--count-add)" },
    { text: updated.length ? `~${shortCount(updated.length)}` : "", color: "var(--accent-ink)" },
    { text: removed.length ? `−${shortCount(removed.length)}` : "", color: "var(--count-del)" },
  ].filter((p) => p.text);
  const spaced = parts.flatMap((p, i) => (i ? [{ text: " " }, p] : [p]));
  const room = width.add + (width.add && width.del ? 1 : 0) + width.del;
  const used = spaced.reduce((n, p) => n + p.text.length, 0);
  return used < room ? [{ text: " ".repeat(room - used) }, ...spaced] : spaced;
}

/** The tree's marks for a viewed file and one changed since, drawn where the tree's sprite isn't. */
export const ViewedMark = () => (
  <svg viewBox="0 0 16 16" width={14} height={14} className="shrink-0">
    <title>Viewed</title>
    <path
      d="M3.5 8.5l3 3 6-7"
      fill="none"
      stroke="var(--green)"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
  </svg>
);
export const ChangedMark = () => (
  <svg viewBox="0 0 16 16" width={14} height={14} className="shrink-0">
    <title>Changed since you viewed it</title>
    <circle cx="8" cy="8" r="6.2" fill="none" stroke="var(--orange)" strokeWidth="1.6" />
    <circle cx="8" cy="8" r="2.4" fill="var(--orange)" />
  </svg>
);

const SPRITE = `<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" aria-hidden="true" style="position:absolute"><symbol id="nit-viewed" viewBox="0 0 16 16">
<path d="M3.5 8.5l3 3 6-7" fill="none" stroke="var(--green)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>
</symbol><symbol id="nit-changed" viewBox="0 0 16 16">
<circle cx="8" cy="8" r="6.2" fill="none" stroke="var(--orange)" stroke-width="1.6"/>
<circle cx="8" cy="8" r="2.4" fill="var(--orange)"/>
</symbol></svg>`;

/** Shows a row's file or folder in the system's file manager, named as that system names it. */
export function inFileManager(path: string, services: ServiceAccessor): MenuItem {
  return {
    label: detectPlatform() === "mac" ? "Reveal in Finder" : "Open in file manager",
    icon: <FolderOpen />,
    run: () =>
      void api
        .reveal(path)
        .catch((e: unknown) =>
          services.get(INotificationService).error(e instanceof Error ? e.message : "Couldn't open the file manager."),
        ),
  };
}

/** Right-click on a row: a file's actions, or marking a whole folder viewed. */
function treeMenu(target: Element, services: ServiceAccessor): MenuItem[] | null {
  const row = target.closest<HTMLElement>("[data-item-path]");
  const path = row?.dataset.itemPath?.replace(/\/$/, "");
  if (!row || !path) return null;
  const s = getState();
  if (row.dataset.itemType !== "file") {
    const inside = s.files.map((f) => f.name).filter((n) => n.startsWith(`${path}/`));
    const all = inside.length > 0 && inside.every((n) => s.viewed.has(n));
    return [
      {
        label: all ? "Mark folder as not viewed" : `Mark ${inside.length} files as viewed`,
        icon: <CheckCircle />,
        run: () => services.get(IViewedService).markViewed(inside, !all),
      },
      { label: "Copy folder path", icon: <Copy />, run: () => services.get(IClipboardService).copy(path, "the path") },
      inFileManager(path, services),
    ];
  }
  return fileMenu(path, services);
}

/** A changed file's actions, for its row in the tree or in the reading order. */
export function fileMenu(path: string, services: ServiceAccessor): MenuItem[] | null {
  const s = getState();
  const index = s.files.findIndex((f) => f.name === path);
  if (index === -1) return null;
  const open = () => services.get(IReviewService).openFile(index);
  const gh = s.github;
  // By the origin's address, so it needs no sign-in: at the pull request's head when known.
  const host = s.data?.web ?? null;
  const link = host && fileLink(host, path, undefined, gh?.status === "ready" ? gh.pr.headSha : host.commit);
  const on = host ? hostName(host) : "";
  const viewed = s.viewed.has(path);
  return [
    { label: "Open", icon: <Page />, run: open },
    {
      label: viewed ? "Mark as not viewed" : "Mark as viewed",
      icon: <CheckCircle />,
      run: () => services.get(IViewedService).markViewed([path], !viewed),
    },
    {
      label: "Comment on file",
      icon: <ChatPlusIn />,
      keys: "C",
      run: () => {
        open();
        services.get(IDraftsService).startFileComment();
      },
    },
    null,
    { label: "Copy path", icon: <Copy />, run: () => services.get(IClipboardService).copy(path, "the path") },
    inFileManager(path, services),
    ...(link
      ? [
          {
            label: `Copy ${on} link`,
            icon: <Link />,
            run: () => services.get(IClipboardService).copy(link, `the ${on} link`),
          },
          {
            label: `Open on ${on}`,
            icon: <OpenNewWindow />,
            run: () => void window.open(link, "_blank", "noopener"),
          },
        ]
      : []),
  ];
}

/**
 * The changed file on screen, which is the row picked in the tree. None while a file outside the
 * review is open: a row picked then opens its diff in that file's place, whoever picked it.
 */
const fileOnScreen = (s: State) => (s.browse ? undefined : currentFileOf(s)?.name);

/** The review's changed files as a tree (Pierre Trees). Selecting a file opens it. */
/** Reads the lockfiles' packages for their rows; a key that changes when any of them comes in. */
function usePackageCounts(files: FileDiffMetadata[]) {
  const rev = useStore((s) => s.rev);
  return useQueries({
    queries: files.filter((f) => isLockfile(f.name)).map((f) => lockfileQuery(rev, f.name, f.prevName)),
    combine: (results) => results.map((r) => (r.data ? packageCounts(r.data) : "")).join("|"),
  });
}

export function ChangedTree() {
  const navigation = useService(INavigationService);
  const review = useService(IReviewService);
  const services = useServices();
  const files = useStoreSelector(store, (s) => s.files, isSameToTree);
  const current = useStore(fileOnScreen);
  const viewed = useStore((s) => s.viewed);
  const packages = usePackageCounts(files);
  const changedSinceViewed = useStore((s) => s.changedSinceViewed);
  // Which files have drafts, not the drafts: typing in one replaces the list.
  const drafts = useStore((s) => s.drafts.map((d) => d.path).join("\n"));
  const news = useStore((s) => newsPaths(s).join("\n"));
  const merge = useMergeCheck();
  const coreview = useStore((s) => s.data?.coreview?.at);
  const rating = useRating();

  // The files the list shows: the ones set aside (Hide generated, tests…) aren't in the tree.
  const paths = useStoreList((s) => listedOf(s).shown);
  // The store already keeps files in the tree's own order (lines.inTreeOrder): hand the tree
  // that order prepared, so it skips shaping and sorting the paths again.
  const preparedInput = preparePresortedFileTreeInput(paths);
  const status = useMemo(() => {
    const inTree = new Set(paths);
    return statusOf(files.filter((f) => inTree.has(f.name)));
  }, [files, paths]);
  const hasStatuses = status.some((f) => f.status !== "modified");
  const { model } = useFileTree({
    preparedInput,
    search: true, // the tree's own filter box: type, ↑↓ through matches, Enter opens, Esc clears
    fileTreeSearchMode: "hide-non-matches",
    labels: {
      searchPlaceholder: "Filter files",
      gitStatusTitles: STATUS_NAMES,
      containsGitStatusTitle: "", // every folder here has changes
    },
    initialExpansion: "open",
    flattenEmptyDirectories: true,
    stickyFolders: true, // a long tree keeps the folders above the top row in view
    itemHeight: ROW,
    initialVisibleRowCount: Math.ceil(window.innerHeight / ROW), // the first render fills the window
    gitStatus: status,
    renderRowDecoration: decoration,
    unsafeCSS: TREE_CSS,
    icons: { set: "complete", colored: true, spriteSheet: SPRITE },
    onSelectionChange: (paths) => {
      const path = paths.at(-1);
      const s = getState();
      if (path && folderItem(model, path)) return pickOnly(model, fileOnScreen(s));
      const index = path ? s.files.findIndex((f) => f.name === path) : -1;
      if (index === -1 || (index === s.current && !s.browse)) return;
      review.openFile(index);
      // Hand the keyboard back to the review: nit's single-letter keys would otherwise go to
      // the tree's type-to-find.
      // Picking from the filter box: close it now (closing hands focus to the tree), then let go.
      if (model.isSearchOpen()) model.closeSearch();
      scheduleAtNextFrame(() => {
        if (document.activeElement?.tagName === "FILE-TREE-CONTAINER") (document.activeElement as HTMLElement).blur();
      });
    },
  });

  const search = useFileTreeSearch(model);
  const q = search.value?.trim() ?? "";
  const names = new Set(files.map((f) => f.name));
  // Matches include the folders that hold them; a match means a file.
  const firstMatch = q ? search.matchingPaths.find((p) => names.has(p)) : undefined;
  const none = !!q && !firstMatch;
  // Enter opens the focused row: keep it on a matching file as the query changes.
  useEffect(() => {
    const focused = model.getFocusedPath();
    if (firstMatch && !(focused && names.has(focused) && search.matchingPaths.includes(focused)))
      model.focusPath(firstMatch);
  }, [model, firstMatch, names, search.matchingPaths]);
  useEffect(() => {
    tree.openSearch = () => model.openSearch();
    tree.reveal = (path) => {
      if (!model.getItem(path)) return false;
      if (model.isSearchOpen() || model.getSearchValue()) model.closeSearch();
      const parts = path.split("/");
      for (let i = 1; i < parts.length; i++) {
        const folder = parts.slice(0, i).join("/");
        folderItem(model, folder)?.expand();
      }
      if (!getState().browse) pickOnly(model, path); // else it would open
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
  const searchRepo = () => {
    setState((s) => ({ search: { ...s.search, query: q } }));
    model.closeSearch();
    navigation.openSearch();
  };

  // A new patch (a reload that changed files) replaces the tree's paths and statuses. The tree
  // opens every folder of new paths: the ones you closed are closed again.
  const applied = useRef({ preparedInput, paths }); // the tree was created with it: no reset on mount
  useEffect(() => {
    if (applied.current.preparedInput !== preparedInput) {
      const closed = foldersOf(applied.current.paths).filter((f) => folderItem(model, f)?.isExpanded() === false);
      model.resetPaths({ preparedInput });
      for (const folder of closed) folderItem(model, folder)?.collapse();
    }
    applied.current = { preparedInput, paths };
    model.setGitStatus(status);
  }, [model, preparedInput, paths, status]);

  // Drafts, viewed and AI-read marks live in the decorations, which read the store when drawn.
  // biome-ignore lint/correctness/useExhaustiveDependencies: redraw when either changes
  useEffect(() => {
    model.setComposition(model.getComposition());
  }, [model, viewed, changedSinceViewed, drafts, news, files, merge, coreview, rating, packages]);

  // Keyboard and palette moves select the file in the tree and keep it in view.
  // biome-ignore lint/correctness/useExhaustiveDependencies: files changing can re-add the path
  useEffect(() => {
    pickOnly(model, current);
    if (!current) return;
    model.focusPath(current); // the tree's own focus, so a redraw can't re-select an old row
    model.scrollToPath(current, { focus: false, offset: "nearest" });
  }, [model, current, files]);

  return (
    <RightClick resolve={(target) => treeMenu(target, services)} className="flex min-h-0 flex-1 flex-col">
      <FileTree
        model={model}
        onPointerOver={(e) => {
          const target = e.nativeEvent.composedPath()[0];
          const row = target instanceof Element ? target.closest<HTMLElement>("[data-item-path]") : null;
          if (row?.dataset.itemPath) review.prepareFile(row.dataset.itemPath);
        }}
        className={`nit-changed min-h-0 ${hasStatuses ? "nit-statuses" : ""} ${none ? "nit-no-match h-9 flex-none" : "flex-1"}`}
        style={withTools(3)}
      />
      {none ? (
        <p className="px-3 pt-0.5 text-caption leading-relaxed text-ink-3">
          No changed file matches “{q}”. {/* Keeps the tree's search box focused, so Esc still clears it. */}
          <button
            type="button"
            onMouseDown={(e) => e.preventDefault()}
            onClick={searchRepo}
            className="text-accent-ink underline-offset-2 hover:underline"
          >
            Search the repository
          </button>
        </p>
      ) : null}
    </RightClick>
  );
}
