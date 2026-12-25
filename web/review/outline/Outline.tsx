import type { FileDiffMetadata } from "@pierre/diffs";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { type ListRange, Virtuoso, type VirtuosoHandle } from "react-virtuoso";
import { FileCoReview, useFileCoReview } from "../../ai/FileCoReview";
import { scheduleAtNextFrame } from "../../base/async";
import { IClipboardService } from "../../platform/clipboardService";
import { changedLines } from "../../platform/lines";
import { ILookupService } from "../../platform/lookupService";
import { enclosingSymbolsOf, INavigationService } from "../../platform/navigationService";
import { type Outline, useImpact, useOutline } from "../../platform/query";
import { currentFileOf } from "../../platform/reviewService";
import { useStore } from "../../platform/state";
import type { ImpactSymbol, Side } from "../../platform/types";
import { useHeld } from "../../platform/useHeld";
import { useService } from "../../platform/useService";
import { EmptyLine } from "../../ui/EmptyState";
import { Field } from "../../ui/Field";
import { fuzzyMatch, paintMatches } from "../../ui/fuzzyMatch";
import { IconButton } from "../../ui/IconButton";
import { ArrowRight, Copy, Funnel, List, Search } from "../../ui/icons";
import { type MenuItem, RightClick } from "../../ui/Menu";
import { TextSegmented } from "../../ui/Segmented";
import { buildOutline, type Entry, jumpTarget } from "./outline-model";

/**
 * One letter per kind, on a chip of its colour as editors draw symbol icons: legible on the panel
 * in every theme (the colours are the theme service's --symbol-* picks), the name still the focus.
 */
const KIND: Record<string, { letter: string; color: string }> = {
  function: { letter: "ƒ", color: "var(--symbol-function)" },
  method: { letter: "m", color: "var(--symbol-function)" },
  class: { letter: "C", color: "var(--symbol-class)" },
  interface: { letter: "I", color: "var(--symbol-type)" },
  type: { letter: "T", color: "var(--symbol-type)" },
  module: { letter: "M", color: "var(--ink-2)" },
  constant: { letter: "c", color: "var(--symbol-variable)" },
  macro: { letter: "#", color: "var(--ink-2)" },
  enum: { letter: "E", color: "var(--symbol-class)" },
  variable: { letter: "v", color: "var(--symbol-variable)" },
  field: { letter: "f", color: "var(--ink-2)" },
  table: { letter: "T", color: "var(--symbol-class)" },
  view: { letter: "V", color: "var(--symbol-class)" },
  policy: { letter: "P", color: "var(--symbol-type)" },
  trigger: { letter: "!", color: "var(--symbol-function)" },
  index: { letter: "i", color: "var(--ink-2)" },
  rule: { letter: ".", color: "var(--symbol-class)" },
  keyframes: { letter: "K", color: "var(--symbol-function)" },
  suite: { letter: "D", color: "var(--symbol-type)" },
  test: { letter: "t", color: "var(--symbol-variable)" },
};
const kindOf = (k: string) => KIND[k] ?? { letter: k.slice(0, 1), color: "var(--ink-2)" };

/** Right-click on a symbol: go to it, find its references, copy its name. */
function symbolMenu(target: Element, lookups: ILookupService, clipboard: IClipboardService): MenuItem[] | null {
  const row = target.closest<HTMLElement>("[data-symbol]");
  const name = row?.dataset.symbol;
  if (!row || !name) return null;
  const go = () => row.click();
  return [
    { label: "Go to", icon: <ArrowRight />, run: go },
    {
      label: (
        <>
          Find references to <code className="font-mono text-caption text-ink">{name}</code>
        </>
      ),
      icon: <List />,
      keys: "g r",
      run: () => {
        go();
        void lookups.lookUp("references", { name });
      },
    },
    null,
    { label: "Copy name", icon: <Copy />, run: () => clipboard.copy(name, "the name") },
  ];
}

type Item = { entry: Entry; side: Side; removed?: boolean } | { heading: string };
const ListPad = () => <div className="h-1" />;

/** How long the last file's outline stays while the next one's is read, before the wait is said. */
const HELD_MS = 200;

/** The outline to show: the file's symbols with what the change did to each, or, for a file opened
 * outside the review, its symbols alone. */
function outlineOf(file: FileDiffMetadata | undefined, outline: Outline | undefined) {
  if (!outline) return null;
  if (!file) return buildOutline(outline.new ?? [], null, new Set(), new Set());
  const { added, removed: gone } = changedLines(file);
  return buildOutline(outline.new ?? [], file.type === "new" ? [] : outline.old, added, gone);
}

/** The symbol the cursor is in, as the file has it now: on a removed line, the one of that name it became. */
function symbolAt(outline: Outline | undefined, { side, line }: { side: Side; line: number }) {
  if (side === "additions") return enclosingSymbolsOf(outline?.new, line).at(-1);
  const was = enclosingSymbolsOf(outline?.old, line).at(-1);
  const away = (s: { line: number }) => Math.abs(s.line - line);
  return outline?.new?.filter((s) => s.name === was?.name).sort((a, b) => away(a) - away(b))[0];
}

/** What the button that keeps only the changed symbols says: how many there are, or why it does nothing. */
function changedLabel(view: ReturnType<typeof outlineOf>) {
  if (!view) return "Only changed symbols";
  const { changedCount: changed, all } = view;
  if (!changed) return "No symbols changed in this file";
  if (changed === all.length) return "Every symbol in this file changed";
  return `Only changed symbols: ${changed} of ${all.length}`;
}

export function OutlinePanel() {
  const navigation = useService(INavigationService);
  const lookups = useService(ILookupService);
  const clipboard = useService(IClipboardService);
  const browse = useStore((s) => s.browse);
  // A file opened outside the review has symbols but no changes.
  const openFile = useStore((s) => (s.browse ? undefined : currentFileOf(s)));
  const openPath = browse?.path ?? openFile?.name;
  // A file opened outside the review has no diff to match, so no old side.
  const read = useOutline(openPath, openFile?.prevName, !browse);
  const loaded = read ? { path: openPath, file: openFile, outline: read } : null;
  // Changing files, the last one's outline stays a moment: the panel doesn't blink.
  const held = useHeld(loaded, HELD_MS);
  const isHeld = held !== loaded;
  const { path, file, outline } = held ?? { path: openPath, file: openFile, outline: undefined };
  // What outside this change still uses each declaration the change touches.
  const impact = useImpact(file?.name);
  const reviewCursor = useStore((s) => s.cursor);
  const browseLine = browse?.line;
  const cursor = browseLine ? { side: "additions" as const, line: browseLine } : reviewCursor;
  // A review reads its changes first; a file with none (or one opened outside the review) lists all.
  const [changedFirst, setChangedFirst] = useState(true);
  // Once the change has a co-review, what it said of the file you are on has a tab beside the outline.
  const reviewed = useStore((s) => !!s.data?.coreview) && !browse;
  const coReview = useFileCoReview(openFile?.name);
  const [tab, setTab] = useState<"outline" | "coreview">("outline");
  const [filter, setFilter] = useState("");
  const view = outlineOf(file, outline);

  const here = isHeld || !cursor ? undefined : symbolAt(outline, cursor);
  const onlyChanged = changedFirst && !!view?.changedCount;
  // Read, and there is nothing in it to list or filter.
  const isEmpty = !!outline && !view?.all.length && !view?.removed.length;
  const isChoice = !!view && view.changedCount > 0 && view.changedCount < view.all.length;
  const shown = view ? (onlyChanged ? view.all.filter((e) => e.status) : view.all) : [];
  // Filtering flattens the tree and ranks by fzf; matched letters are painted, not wrapped.
  const q = filter.trim();
  const found = q ? fuzzyMatch(shown, q, (e) => e.name) : null;
  const rows = found ? found.map((r) => ({ ...r.item, depth: 0 })) : shown;
  // One virtualized list: a file can have thousands of symbols, and only the visible rows are drawn.
  const gone = q ? fuzzyMatch(view?.removed ?? [], q, (e) => e.name) : null;
  const removed = gone ? gone.map((r) => r.item) : (view?.removed ?? []);
  const items: Item[] = [
    ...rows.map((entry) => ({ entry, side: "additions" as const })),
    ...(removed.length ? [{ heading: "Removed" }] : []),
    ...removed.map((s) => ({ entry: { ...s, depth: 0, status: null }, side: "deletions" as const, removed: true })),
  ];
  const scroller = useRef<HTMLElement | null>(null);
  const list = useRef<VirtuosoHandle>(null);
  const visible = useRef<ListRange>({ startIndex: 0, endIndex: 0 });
  // Matched letters are painted with CSS highlights; rows mount as they scroll in, so repaint then too.
  const marks = new Map([...(found ?? []), ...(gone ?? [])].map((r) => [`${r.item.line}:${r.item.name}`, r.positions]));
  const paint = () => paintMatches("nit-outline", scroller.current, marks);
  useEffect(() => paintMatches("nit-outline", scroller.current, marks), [marks]);
  useEffect(() => () => void CSS.highlights?.delete("nit-outline"), []);
  // Follow the cursor: the symbol it's in stays in view as you move through the code.
  const hereIndex = here ? rows.findIndex((e) => e === here || (e.line === here.line && e.name === here.name)) : -1;
  // Another file's symbols: from the one the cursor is in, or the top, before they are painted.
  // biome-ignore lint/correctness/useExhaustiveDependencies: where the list opens, once for each file
  useLayoutEffect(() => {
    list.current?.scrollToIndex(hereIndex >= 0 ? { index: hereIndex, align: "center" } : 0);
  }, [path]);
  useEffect(() => {
    if (hereIndex < 0) return;
    // A frame later: when the outline has just arrived, the list takes its new rows first.
    const scrolling = scheduleAtNextFrame(() => {
      const { startIndex, endIndex } = visible.current;
      if (hereIndex < startIndex || hereIndex > endIndex)
        list.current?.scrollToIndex({ index: hereIndex, align: "center" });
    });
    return () => scrolling.dispose();
  }, [hereIndex]);

  return (
    <section aria-label="Outline" className="flex min-h-0 flex-1 flex-col">
      {reviewed ? (
        <div className="shrink-0 px-2 pt-2">
          <TextSegmented
            label="What is shown of this file"
            value={tab}
            onChange={setTab}
            options={[
              { value: "outline", label: "Symbols" },
              {
                value: "coreview",
                label: (
                  <>
                    Co-review
                    {coReview?.waiting.length ? (
                      <span className="ml-1 text-ink-3 tabular-nums">{coReview.waiting.length}</span>
                    ) : null}
                  </>
                ),
              },
            ]}
          />
        </div>
      ) : null}
      {reviewed && tab === "coreview" ? (
        coReview ? (
          <FileCoReview said={coReview} />
        ) : (
          <EmptyLine className="flex-1 px-3">The co-review said nothing about this file.</EmptyLine>
        )
      ) : (
        <>
          <div className={`flex shrink-0 items-center gap-1 px-2 pt-2 pb-1.5 ${isEmpty ? "hidden" : ""}`}>
            <Field
              className="min-w-0 flex-1"
              icon={<Search />}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && rows[0]) {
                  const target = jumpTarget(rows[0], "additions", onlyChanged);
                  void navigation.revealSymbol(rows[0], target.side, target.line);
                } else if (e.key === "Escape" && filter) setFilter("");
                else if (e.key === "Escape") e.currentTarget.blur();
                else return;
                e.preventDefault();
                e.stopPropagation();
              }}
              placeholder="Filter symbols"
              aria-label="Filter symbols"
              spellCheck={false}
            />
            <IconButton
              size="sm"
              label={changedLabel(view)}
              // Off where it would change nothing, and says so: none of the symbols changed, or all did.
              disabled={!!view && !isChoice}
              explained
              aria-pressed={changedFirst && (!view || isChoice)}
              className="aria-pressed:text-accent-ink"
              onClick={() => setChangedFirst(!changedFirst)}
            >
              <Funnel />
            </IconButton>
          </div>
          <RightClick
            resolve={(target) => symbolMenu(target, lookups, clipboard)}
            className={`flex min-h-0 flex-1 flex-col ${isHeld ? "pointer-events-none" : ""}`}
          >
            <div className="relative shrink-0 px-1.5 empty:hidden">
              {!outline ? (
                // Over the list, not in it: the symbols then come in where they stay.
                <div className="coming absolute inset-x-1.5 top-0">
                  <EmptyLine>Reading symbols…</EmptyLine>
                </div>
              ) : null}
              {isEmpty ? (
                <EmptyLine>
                  {outline.new || outline.old ? "No symbols in this file." : "No outline for this file."}
                </EmptyLine>
              ) : null}
              {view && !isEmpty && filter.trim() && !rows.length ? (
                <EmptyLine>No symbol matches “{filter.trim()}”.</EmptyLine>
              ) : null}
              {onlyChanged && !filter.trim() && !rows.length ? (
                <EmptyLine>No symbols changed in this file.</EmptyLine>
              ) : null}
            </div>
            <Virtuoso
              // One list for every file, kept when it has no rows: mounted anew, it draws nothing on its first frame.
              initialTopMostItemIndex={hereIndex >= 0 ? { index: hereIndex, align: "center" } : 0}
              ref={list}
              // Its rows take the keyboard, not the list around them.
              tabIndex={-1}
              className="min-h-0 flex-1 scrolls"
              scrollerRef={(el) => {
                scroller.current = el instanceof HTMLElement ? el : null;
              }}
              data={items}
              computeItemKey={(_, item) =>
                "heading" in item ? `h:${item.heading}` : `${item.side}:${item.entry.line}:${item.entry.name}`
              }
              increaseViewportBy={280}
              rangeChanged={(r) => {
                visible.current = r;
              }}
              itemsRendered={paint}
              components={{ Header: ListPad, Footer: ListPad }}
              itemContent={(_, item) =>
                "heading" in item ? (
                  <div className="px-3 pt-3 pb-1 text-caption font-medium text-ink-3">{item.heading}</div>
                ) : (
                  <SymbolRow
                    entry={item.entry}
                    active={
                      !item.removed &&
                      (here === item.entry || (here?.line === item.entry.line && here.name === item.entry.name))
                    }
                    removed={item.removed}
                    side={item.side}
                    changedView={!item.removed && onlyChanged}
                    impact={impact?.get(item.entry.name)}
                  />
                )
              }
            />
          </RightClick>
        </>
      )}
    </section>
  );
}

function SymbolRow({
  entry,
  active = false,
  removed = false,
  side,
  changedView = false,
  impact,
}: {
  entry: Entry;
  active?: boolean;
  removed?: boolean;
  side: Side;
  changedView?: boolean;
  impact?: ImpactSymbol;
}) {
  const navigation = useService(INavigationService);
  const k = kindOf(entry.kind);
  // Only for the row the count is about: a removed declaration's uses are what it breaks.
  const used = impact && impact.removed === removed ? impact : undefined;
  const usedBy = used
    ? `${removed ? "still used" : "used"} on ${used.uses} ${used.uses === 1 ? "line" : "lines"} in ${used.files} ${
        used.files === 1 ? "file" : "files"
      } this change doesn't touch${used.ambiguous ? " (by name)" : used.byString ? " (where SQL or a string names it)" : ""}`
    : "";
  return (
    <button
      type="button"
      onClick={() => {
        const target = jumpTarget(entry, side, changedView);
        void navigation.revealSymbol(entry, target.side, target.line);
      }}
      data-symbol={entry.name}
      aria-current={active || undefined}
      title={`${entry.kind} ${entry.name}, lines ${entry.line}–${entry.endLine}${usedBy ? `, ${usedBy}` : ""}`}
      className="relative flex h-6 w-full min-w-0 items-center gap-1.5 pr-3 text-left hover:bg-hover aria-current:bg-open-row"
      style={{ paddingLeft: 12 + Math.min(entry.depth, 6) * 12 }}
    >
      {/* The change bar an editor draws beside its lines. */}
      {entry.status ? (
        <span
          className={`absolute inset-y-0 left-0 w-0.5 ${entry.status === "added" ? "bg-green" : "bg-orange"}`}
          title={entry.status === "added" ? "Added in this diff" : "Changed in this diff"}
        />
      ) : null}
      {/* A removed symbol keeps its kind's letter and colour: its struck-through name says the rest. */}
      <span
        aria-hidden
        className="flex size-4 shrink-0 items-center justify-center font-mono text-caption font-medium"
        style={{ color: k.color }}
      >
        {k.letter}
      </span>
      <span
        className={`min-w-0 flex-1 truncate text-body ${removed ? "text-ink-3 line-through decoration-red/60" : active ? "text-ink" : "text-ink-2"}`}
      >
        <span data-hl={`${entry.line}:${entry.name}`}>{entry.name}</span>
        {entry.renamedFrom ? (
          <span className="ml-1.5 text-caption text-ink-3" title={`Renamed from ${entry.renamedFrom}`}>
            <span aria-hidden>← </span>
            <span className="sr-only">renamed from </span>
            {entry.renamedFrom}
          </span>
        ) : null}
      </span>
      {used ? (
        <span
          className={`shrink-0 font-mono text-micro leading-none tabular-nums ${removed ? "text-orange" : "text-ink-3"}`}
        >
          <span aria-hidden>↗</span>
          {used.uses}
          <span className="sr-only"> uses outside this change</span>
        </span>
      ) : null}
    </button>
  );
}
