/**
 * The docs' pages in the order the site lists them, each under its group. A page's id is its
 * file's name in pages/ and its address on the site (`/<id>/`): a page that moves keeps its id.
 * docs.test.ts checks that every file in pages/ is here once, and that each one reads.
 */
export const TOC = [
  { group: "Start", pages: ["first-review", "launchpad"] },
  {
    group: "Reading the change",
    pages: ["moving-around", "definitions", "search", "less-to-read", "pull-request", "merge-conflicts", "take-back"],
  },
  { group: "Reviewing", pages: ["comments", "post-review"] },
  { group: "nit Pro", pages: ["ai", "mcp"] },
  { group: "Your setup", pages: ["settings", "keyboard", "privacy", "troubleshooting"] },
] as const;

export type DocsPageId = (typeof TOC)[number]["pages"][number];

/**
 * nit's docs are on its website, under /docs/: this folder, built from pages/
 * here by scripts/docs.ts. nit opens them in the browser at the page for what you are doing.
 */
export const DOCS_URL = "https://nit.sidwebworks.com/docs";

/** A docs page's address, or the docs' first page. */
export function docsUrl(page?: DocsPageId) {
  return `${DOCS_URL}/${page ? `${page}/` : ""}`;
}

/** Opens a docs page in a tab of its own, so the review stays as it is. */
export function openDocs(page?: DocsPageId) {
  window.open(docsUrl(page), "_blank", "noopener");
}
