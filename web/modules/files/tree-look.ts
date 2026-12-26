/** A row's height, in every list of files. */
export const ROW = 24;

// The tree draws in its own shadow root; these map it onto nit's tokens and type.
export const TREE_STYLE = {
  "--trees-font-family-override": "var(--font-sans)",
  "--trees-font-size-override": "13px",
  "--trees-fg-override": "var(--ink-2)",
  "--trees-fg-muted-override": "var(--ink-3)",
  "--trees-bg-override": "var(--canvas)", // truncation markers paint this over the name
  "--trees-bg-muted-override": "var(--hover)",
  "--trees-accent-override": "var(--accent)",
  "--trees-border-color-override": "var(--line)",
  "--trees-selected-bg-override": "var(--open-row)",
  "--trees-selected-fg-override": "var(--ink)",
  "--trees-selected-focused-border-color-override": "transparent",
  "--trees-focus-ring-color-override": "color-mix(in oklch, var(--accent) 70%, transparent)",
  "--trees-git-added-color-override": "var(--green)",
  "--trees-git-modified-color-override": "var(--ink)",
  "--trees-git-deleted-color-override": "var(--red)",
  "--trees-git-renamed-color-override": "var(--accent-ink)",
  "--trees-status-added-override": "var(--green)",
  "--trees-status-modified-override": "var(--ink-2)",
  "--trees-status-deleted-override": "var(--red)",
  "--trees-status-renamed-override": "var(--accent-ink)",
  // Rows run from edge to edge, as an editor's do.
  "--trees-padding-inline-override": "0px",
  "--trees-item-margin-x-override": "0px",
  "--trees-item-padding-x-override": "12px",
  "--trees-level-gap-override": "2px", // 16px a level: deep rows keep room for the name
  "--trees-git-lane-width-override": "8px",
  "--trees-border-radius-override": "0px",
  "--trees-indent-guide-bg-override": "var(--line-strong)",
  "--trees-scrollbar-thumb-override": "var(--line-strong)",
} as React.CSSProperties;

/** The room the buttons beside the filter take from it: see `TreeTools`. */
export const withTools = (count: number) =>
  ({ ...TREE_STYLE, "--tree-tools": `${count * 24 + 6}px` }) as React.CSSProperties;

// Counts never give way to a long name. Flattened paths keep their useful end
// instead of squeezing every directory into a separate ellipsis.
/** What a file's mark says when you point at it, and a screen reader after the file's name. */
export const STATUS_NAMES = {
  added: "Added",
  deleted: "Deleted",
  ignored: "Ignored",
  modified: "Modified",
  renamed: "Renamed",
  untracked: "Untracked",
};

export const TREE_CSS = `
/* The filter box: quiet until focused, a magnifier before the text and the / key after it. */
[data-file-tree-search-container] { position: relative; padding-inline: 8px calc(8px + var(--tree-tools, 0px)); margin-block: 8px 6px; }
[data-file-tree-search-input] {
  box-sizing: border-box; width: 100%; min-width: 0; height: 28px; padding-inline: 28px 32px; border: 0; border-radius: 6px;
  font-family: var(--font-sans); font-size: 13px; color: var(--ink);
  background: var(--field);
}
[data-file-tree-search-input]::placeholder { color: var(--ink-3); }
[data-file-tree-search-input]:hover { background: var(--hover); }
[data-file-tree-search-input]:focus { background: transparent; box-shadow: inset 0 0 0 1px var(--accent); }
[data-file-tree-search-container]::before {
  content: ""; position: absolute; left: 16px; inset-block: 0; margin-block: auto; width: 14px; height: 14px;
  background: var(--ink-3); pointer-events: none;
  mask: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.5' stroke-linecap='round'%3E%3Ccircle cx='11' cy='11' r='7'/%3E%3Cpath d='m20 20-3.5-3.5'/%3E%3C/svg%3E") center / contain no-repeat;
}
[data-file-tree-search-container]::after {
  content: "/"; position: absolute; right: calc(14px + var(--tree-tools, 0px)); inset-block: 0; margin-block: auto;
  display: grid; place-items: center; min-width: 16px; height: 16px;
  font: 500 11px/1 var(--font-sans); color: var(--ink-3); pointer-events: none;
}
[data-file-tree-search-container]:has(input:focus, input:not(:placeholder-shown))::after { display: none; }
/* Every folder of the changed files has a change in it and most files are modified: only the rest is
   marked, and where one is, every row keeps the letter's place so the counts line up. */
[data-item-type="file"] > [data-item-section="git"] { font-family: var(--font-mono); font-size: 11px; font-weight: 500; }
[data-item-git-status="modified"] > [data-item-section="git"] { color: var(--ink-3); }
:host(.nit-changed) [data-item-section="git"] { display: none; }
:host(.nit-statuses) [data-item-type="file"] [data-item-section="git"] { display: flex; visibility: hidden; }
:host(.nit-changed) :is([data-item-git-status="added"], [data-item-git-status="deleted"], [data-item-git-status="renamed"]) [data-item-section="git"] { visibility: visible; }
/* The page's own scrollbar, over the rows where the system draws it there. */
[data-file-tree-virtualized-scroll] { overscroll-behavior: none; scrollbar-gutter: stable; scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent; }
/* The folders kept above the top row, set off from the rows that pass under them. */
[data-file-tree-sticky-overlay-content] { box-shadow: 0 1px var(--line); }
[data-icon-name="file-tree-icon-chevron"] { width: 12px; height: 12px; }
/* Only the folder you clicked turns its arrow: the tree draws other rows in the places the fold frees,
   and theirs would turn with it. */
[data-type="item"]:hover [data-icon-name="file-tree-icon-chevron"] { transition: transform var(--turn) var(--ease-in-out); }
/* A folder you clicked needs no ring: it is for the one the arrow keys are on (styles/base.css). */
[data-item-type="folder"][data-item-focused="true"]::before { outline-color: var(--folder-ring) !important; }
/* The row is what you click: a part of a flattened path isn't a link of its own. */
[data-item-flattened-subitem]:hover { text-decoration: none; }
/* The small mono type beside a name sits on the name's baseline. */
[data-item-section="git"], [data-item-section="decoration"] > span:not(:has(svg)) { position: relative; top: 1px; }
/* Read already: the name steps back, so the ones left stand out. */
[data-type="item"]:not([data-item-selected]):has(use[href="#nit-viewed"]) :is([data-item-section="icon"], [data-item-section="content"]) { opacity: 0.55; }
/* The guides down the folders are there as soon as the pointer is. */
[data-item-section="spacing-item"] { transition: none; }
/* A row passing under the pointer is another folder's: its arrow doesn't turn into place. */
[data-is-scrolling] :is([data-type="item"], [data-type="item"] *) { transition-duration: 0s !important; }
@container style(--still: 1) { * { transition-duration: 0s !important; } }
/* Counts are for the row you are on; at rest the names lead. */
[data-type="item"] { --count-add: var(--ink-3); --count-del: var(--ink-3); }
[data-type="item"]:is(:hover, [data-item-selected], [data-item-context-hover]) { --count-add: var(--green-ink); --count-del: var(--red-ink); }
/* With no match the tree falls back to every folder, closed: nit shows its note instead. */
:host(.nit-no-match) [data-file-tree-virtualized-scroll] { display: none; }
/* The tree covers its rows while it scrolls and just after, so a click then did nothing. */
[data-is-scrolling]::after { content: none !important; }
[data-is-scrolling] [data-type="item"] { pointer-events: auto; }
[data-item-section="content"] { flex: 1 1 0; min-width: 0; }
[data-item-flattened-subitems] { display: flex; min-width: 0; max-width: 100%; gap: 0; font-size: 0; }
[data-item-flattened-subitem] { min-width: 0; margin: 0; font-size: var(--trees-font-size); }
[data-item-flattened-subitem]:nth-last-of-type(n + 3) { display: none; }
[data-item-flattened-subitem]:nth-last-of-type(2) { display: flex; flex: 0 999999 auto; align-items: center; }
[data-item-flattened-subitem]:nth-last-of-type(2):not(:first-of-type)::before {
  content: "… / "; flex: none; white-space: pre;
}
[data-item-flattened-subitem]:nth-last-of-type(2)::after {
  content: " / "; flex: none; white-space: pre;
}
[data-item-flattened-subitem]:last-of-type { display: flex; flex: 0 1 auto; min-width: 4ch; }
[data-item-flattened-subitem] > [data-truncate-container] { min-width: 0; }
/* The counts share a column at the right, however long the name. */
[data-item-section="decoration"] { flex: 0 0 auto; margin-left: auto; overflow: visible; }
[data-item-section="decoration"] > span {
  max-width: none; font-family: var(--font-mono); font-size: 11px; font-variant-numeric: tabular-nums;
  white-space: pre;
}
/* A narrow tree keeps room for the names: the +/− counts give way (the viewed and changed marks stay). */
:host { container: nit-tree / inline-size; }
@container nit-tree (max-width: 260px) { [data-item-section="decoration"] > span { display: none; } }`;
