import type { Side } from "../server/wire";
import type { Beside, Page } from "./state";

/** A file of the review, a line of it (0 for none), and whether it is shown whole. */
export type PlaceInReview = { path: string; line: number; side: Side; isWhole: boolean };

/**
 * Where the page's address leads. `?file=a/b.ts&line=42` (`&side=old` for a removed line, `&whole` for
 * the full file), or `?open=c/d.ts&line=7` for a file outside the review; `?search=text(&regex&case)`
 * for the search screen; `&panel=settings&page=ai` (or review, pr, commits, ai) for what is open over
 * it. index.html reads it too, before any script of the page has come.
 */
export type Address = {
  /** A file of the review. */
  file: string | null;
  /** A file outside the review, in place of `file`. */
  open: string | null;
  /** 0 for none. */
  line: number;
  side: Side;
  isWhole: boolean;
  search: { query: string; regex: boolean; caseSensitive: boolean } | null;
  panel: string | null;
  /** Settings' page. */
  page: string | null;
};

/** The parameters the address owns; any other (`?debug`) is kept as it is. */
const KEYS = ["file", "open", "line", "side", "whole", "search", "regex", "case", "panel", "page"];

export function readAddress(search: string): Address {
  const q = new URLSearchParams(search);
  const query = q.get("search");
  return {
    file: q.get("file"),
    open: q.get("open"),
    line: Number(q.get("line")) || 0,
    side: q.get("side") === "old" ? "deletions" : "additions",
    isWhole: q.has("whole"),
    search: query === null ? null : { query, regex: q.has("regex"), caseSensitive: q.has("case") },
    panel: q.get("panel"),
    page: q.get("page"),
  };
}

/** `search` leading to `address` instead, with `?`, or "" when nothing is left. */
export function writeAddress(search: string, address: Address): string {
  const q = new URLSearchParams(search);
  for (const key of KEYS) q.delete(key);
  if (address.search) {
    q.set("search", address.search.query);
    if (address.search.regex) q.set("regex", "");
    if (address.search.caseSensitive) q.set("case", "");
  }
  if (address.open !== null) {
    q.set("open", address.open);
    if (address.line) q.set("line", String(address.line));
  } else if (address.file !== null) {
    q.set("file", address.file);
    if (address.line) q.set("line", String(address.line));
    if (address.side === "deletions") q.set("side", "old");
    if (address.isWhole) q.set("whole", "");
  }
  if (address.panel !== null) q.set("panel", address.panel);
  if (address.page !== null) q.set("page", address.page);
  // Bare flags (?whole, ?debug), and paths with readable slashes.
  const written = q
    .toString()
    .replace(/=(&|$)/g, "$1")
    .replaceAll("%2F", "/");
  return written ? `?${written}` : "";
}

const here = () => (typeof location === "undefined" ? { pathname: "", search: "" } : location);

/** The page's address now, so the first frame already shows where it leads. */
export const addressNow = () => readAddress(here().search);

/** The address's `panel` word for each page in place of the code. */
const PAGE_PANELS = { pr: "overview", commits: "commits" } as const satisfies Record<string, Exclude<Page, "files">>;
export type PagePanel = keyof typeof PAGE_PANELS;

/**
 * What the address's `panel` word opens in the review: a page in place of the code (none: the files),
 * and the tab beside it for `review` and `ai`, which only a link opens.
 */
export const placeOfPanel = (panel: string | null): { page: Page; beside?: Beside } => {
  if (panel === "review") return { page: "files", beside: "comments" };
  if (panel === "ai") return { page: "files", beside: "ai" };
  return { page: panel !== null && Object.hasOwn(PAGE_PANELS, panel) ? PAGE_PANELS[panel as PagePanel] : "files" };
};

/** The address's `panel` word for a page in place of the code: none for the files. */
export const panelOfPage = (page: Page): PagePanel | null =>
  (Object.keys(PAGE_PANELS) as PagePanel[]).find((panel) => PAGE_PANELS[panel] === page) ?? null;

/** Whether the address leads to a review's code and asks for nothing focus mode puts away. index.html reads it too. */
export const isCodeInAddress = (address = addressNow(), pathname = here().pathname) =>
  pathname.startsWith("/r/") && [null, "settings"].includes(address.panel) && address.search === null;

/** The place in the address, so the review's first draw is of that one. */
export function placeInAddress(address = addressNow()): PlaceInReview | null {
  return address.file === null
    ? null
    : { path: address.file, line: address.line, side: address.side, isWhole: address.isWhole };
}
