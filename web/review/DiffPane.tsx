import { Toggle } from "@base-ui/react/toggle";
import {
  type CodeViewDiffItem,
  type DiffLineAnnotation,
  type DiffTokenEventBaseProps,
  type FileDiffEditCompleteEvent,
  type FileDiffMetadata,
  parseDiffFromFile,
  type SelectedLineRange,
  type TokenEventBase,
} from "@pierre/diffs";
import { CodeView, type CodeViewHandle, useStableCallback } from "@pierre/diffs/react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AskAnnotation, AskChip } from "../ai/Ask";
import { CoReviewNoteRow } from "../ai/CoReviewNote";
import { coReviewNotesFor } from "../ai/coReviewNotes";
import { FindingsBar } from "../ai/FindingsBar";
import { createCounter } from "../base/createCounter";
import { onDom } from "../base/event";
import { hashText } from "../base/hash";
import { DraftAnnotation } from "../conversation/Comments";
import { MessageSlot } from "../conversation/Message";
import { CheckAnnotationRow } from "../conversation/PullRequest";
import { ThreadAnnotation } from "../conversation/Threads";
import { type At, api } from "../platform/api";
import { otherThanPullRequest } from "../platform/bases";
import { IDraftsService } from "../platform/draftsService";
import { IHoverService } from "../platform/hoverService";
import { ILayoutService } from "../platform/layoutService";
import {
  lineDiffOf,
  rowIndexOf,
  rows,
  rowsBetween,
  rowText,
  stats,
  withoutMarks,
  withTokenDiff,
} from "../platform/lines";
import { ILookupService } from "../platform/lookupService";
import { enclosingSymbolsOf, INavigationService } from "../platform/navigationService";
import { INotificationService } from "../platform/notificationService";
import { fileQuery, tokenDiffQuery, useOutline } from "../platform/query";
import { currentFileOf, IReviewService } from "../platform/reviewService";
import { getState, type Point, setState, useStore } from "../platform/state";
import { ISuggestionService } from "../platform/suggestionService";
import { useTheme } from "../platform/themeService";
import { ITokenLinkService, isLinkModifier } from "../platform/tokenLinkService";
import type { Side } from "../platform/types";
import { useService, useServices } from "../platform/useService";
import { IViewedService } from "../platform/viewedService";
import { Button, ButtonKey } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { AlignJustify, Check, PixelDiff, ViewColumns2 } from "../ui/icons";
import { LineCounts } from "../ui/LineCounts";
import { opensMenu, RightClick, selectionOf } from "../ui/Menu";
import { basename } from "../ui/paths";
import { Segmented, TextSegmented } from "../ui/Segmented";
import { Spinner } from "../ui/Spinner";
import { Tooltip } from "../ui/Tooltip";
import { ChangeRuler } from "./ChangeRuler";
import { HIGHLIGHTER } from "./Code";
import {
  CODE_SCROLL,
  DIFF_CSS,
  findRow,
  followScroll,
  lineOf,
  restCursor,
  revealIn,
  SPLIT_MIN,
  setSplitFits,
  useCodeMetrics,
  usePagedCode,
} from "./code-view";
import { ChangeStepper, FileActions } from "./FileHeaderParts";
import { FilePath } from "./FilePath";
import { FocusBar } from "./Focus";
import { ImageDiff } from "./ImageDiff";
import { hasPixelDiff, isImage } from "./images";
import { draggedRange, lineMenu, selectionEnd } from "./line-menu";
import { NoLines } from "./NoLines";
import { openPackage } from "./PackageCard";
import { PeekAnnotation } from "./Peek";
import { useIsColoured } from "./pool";
import { SelectionBar } from "./SelectionBar";
import { StaleBar } from "./StaleBar";
import { StickyScope } from "./StickyScope";

type Meta =
  | { id: string }
  | { peek: true }
  | { thread: string }
  | { suggesting: true }
  | { asking: true }
  | { ask: string }
  | { ci: string }
  | { note: number };

// CodeView only updates a controlled item when its version changes.
/**
 * Each item a new version, page-wide: Pierre compares an item's version with the last it drew, which
 * can be from before this pane last mounted, so a counter per mount would repeat one.
 */
const nextDiffVersion = createCounter();

/** Under the lines being edited into a suggestion: what's happening and how to finish. */
function SuggestingBar() {
  const suggestions = useService(ISuggestionService);
  const sg = useStore((s) => s.suggesting);
  if (!sg) return null;
  return (
    <MessageSlot>
      <div className="flex min-h-9 flex-wrap items-center gap-x-3 gap-y-1 border-y border-accent bg-canvas py-1.5 pr-2 pl-3 text-body">
        <span className="text-ink">
          Suggesting a change to {sg.start === sg.end ? `line ${sg.start}` : `lines ${sg.start}–${sg.end}`}
        </span>
        <span className="text-ink-3">Edit the code above</span>
        <span className="ml-auto flex items-center gap-2">
          <Button tone="ghost" size="sm" onClick={() => suggestions.finishSuggestion(false)}>
            Cancel <ButtonKey>Esc</ButtonKey>
          </Button>
          <Button tone="primary" size="sm" onClick={() => suggestions.finishSuggestion(true)}>
            Done <ButtonKey tone="primary">⌘↵</ButtonKey>
          </Button>
        </span>
      </div>
    </MessageSlot>
  );
}

/**
 * Brings the cursor row into view, vertically only (scrollIntoView would also shift a wide split
 * view sideways). Off screen (a jump) centres it; near an edge (j/k) nudges it. A freshly
 * remounted diff draws a frame or two late, so it retries briefly.
 */
/**
 * The scroll region CodeView owns: it anchors and virtualizes the rows itself, so the browser's
 * own scroll anchoring stays off, and containment keeps its layout from reaching the page.
 */
/**
 * Row height for Pierre's virtualizer. It assumes 20px unless told; with a bigger code size
 * (Settings) rows are taller than that, so the end of a long file was out of reach and scrolling
 * jumped as it corrected itself. Same rounding as --diffs-line-height in style.css.
 */
/** Whether an element is at least `min` px wide, following it as the window or its panels resize. */
function usePaneWide(el: HTMLElement | null, min: number, onChange: (wide: boolean) => void) {
  const [wide, setWide] = useState(true);
  useEffect(() => {
    if (!el) return;
    const watch = new ResizeObserver(([entry]) => {
      const fits = entry.contentRect.width >= min;
      setWide(fits);
      onChange(fits);
    });
    watch.observe(el);
    return () => watch.disconnect();
  }, [el, min, onChange]);
  return wide;
}

/** A label with a shorter form for a narrow pane. */
function Wide({ short, children }: { short: string; children: string }) {
  return (
    <>
      <span className="@max-2xl/pane:hidden">{children}</span>
      <span className="@2xl/pane:hidden">{short}</span>
    </>
  );
}

/** Where a token in the review's diff is: the old path for a removed line. */
function tokenAt(side: Side, line: number): At | null {
  const f = currentFileOf(getState());
  return f ? { path: side === "deletions" ? (f.prevName ?? f.name) : f.name, side, line } : null;
}

const isOnNumber = (e: Event) =>
  e.composedPath().some((n) => n instanceof Element && n.matches("[data-column-number]"));

/** What says something about the cursor's line would be gone before the click on it lands. */
const isAboutCursor = (e: Event) => e.target instanceof Element && e.target.closest("[data-about-cursor]") !== null;

/** The cursor stays where it is, undrawn, and its range is let go. */
const quietCursor = () =>
  setState((s) => (s.cursor && s.cursor !== s.quietCursor ? { quietCursor: s.cursor, anchor: null } : {}));

const toPoint = (side: SelectedLineRange["side"], line: number) => ({ side: side ?? ("additions" as const), line });

const STYLE_OPTIONS = [
  { value: "split" as const, label: "Split", icon: <ViewColumns2 width={14} height={14} />, keys: "s" },
  { value: "unified" as const, label: "Unified", icon: <AlignJustify width={14} height={14} />, keys: "s" },
];
/** A changed picture's own layouts: side by side, stacked, or its pixel diff. */
const IMAGE_OPTIONS = [
  { value: "split" as const, label: "Side by side", icon: <ViewColumns2 width={14} height={14} />, keys: "s" },
  { value: "unified" as const, label: "Stacked", icon: <AlignJustify width={14} height={14} />, keys: "s" },
  { value: "diff" as const, label: "Pixel diff", icon: <PixelDiff width={14} height={14} />, keys: "d" },
];

/**
 * The file's diff since you marked it viewed: your viewed copy against the file now. Null until
 * loaded, or when nit didn't keep the viewed copy (a file marked before it did).
 */
function useSinceViewed(file: FileDiffMetadata | null, on: boolean) {
  const review = useService(IReviewService);
  const notifications = useService(INotificationService);
  // Kept with its file, so the last one's is never drawn for this one.
  const [since, setSince] = useState<{ file: FileDiffMetadata; diff: FileDiffMetadata } | null>(null);
  useEffect(() => {
    if (!file || !on) return;
    let alive = true;
    void Promise.all([api.viewedText(file.name), review.getFileContents(file)]).then(
      ([then, now]) => {
        if (!alive) return;
        if (then.text === null || now.new === null) {
          setState({ sinceViewed: null });
          return notifications.error("nit didn't keep this file as you viewed it, so it can't show just what changed.");
        }
        setSince({
          file,
          diff: parseDiffFromFile(
            { name: file.name, contents: then.text, cacheKey: `viewed:${file.name}:${hashText(then.text)}` },
            { name: file.name, contents: now.new },
          ),
        });
      },
      (e) => {
        if (!alive) return;
        setState({ sinceViewed: null });
        notifications.error(`Couldn't show what changed since you viewed it: ${e instanceof Error ? e.message : e}`);
      },
    );
    return () => {
      alive = false;
    };
  }, [file, on, notifications, review]);
  return on && since?.file === file ? since.diff : null;
}

export function DiffPane() {
  const lookups = useService(ILookupService);
  const suggestions = useService(ISuggestionService);
  const draftsService = useService(IDraftsService);
  const navigation = useService(INavigationService);
  const review = useService(IReviewService);
  const layout = useService(ILayoutService);
  const viewedMarks = useService(IViewedService);
  const services = useServices();
  const hover = useService(IHoverService);
  const tokenLinks = useService(ITokenLinkService);
  const codeView = useRef<CodeViewHandle<Meta, undefined>>(null);
  const metrics = useCodeMetrics();
  const file = useStore((s) => currentFileOf(s));
  const style = useStore((s) => s.style);
  const focus = useStore((s) => s.focusMode);
  const imageDiff = useStore((s) => s.imageDiff);
  // Pierre throws on expandUnchanged for a partial diff, so only once the file's full text is in.
  const full = useStore((s) => (file ? s.fullFiles.has(file.name) && !file.isPartial : false));
  const viewed = useStore((s) => (file ? s.viewed.has(file.name) : false));
  // A key of this file's notes (where each sits), not the drafts themselves: typing in one
  // replaces the list, and the whole diff would redraw per keystroke.
  const draftsHere = useStore((s) =>
    file
      ? JSON.stringify(
          s.drafts.filter((d) => d.path === file.name && !d.replyTo).map((d) => [d.id, d.side, d.end] as const),
        )
      : "[]",
  );
  const cursor = useStore((s) => s.cursor);
  const anchor = useStore((s) => s.anchor);
  const quiet = useStore((s) => s.cursor === s.quietCursor);

  const { darkThemeName: darkTheme, lightThemeName: lightTheme, resolvedColorScheme: scheme } = useTheme();

  const prefs = useStore((s) => s.prefs);
  const changedSince = useStore((s) => (file ? s.changedSinceViewed.has(file.name) : false));
  const sinceOn = useStore((s) => !!file && s.sinceViewed === file.name);
  const sinceDiff = useSinceViewed(file, sinceOn);
  // "Syntax" marks what changed inside a line by syntax token where nit reads the language;
  // elsewhere Pierre's word diff shows.
  const rev = useStore((s) => s.rev);
  const tokenQuery = useQuery({
    ...tokenDiffQuery(rev, file?.name ?? ""),
    enabled: !!file && prefs.inlineChanges === "syntax" && !sinceOn,
  });
  const tokens = tokenQuery.data;
  // No marks inside a line until the answer is in, so the word diff never flashes before the token one.
  const shown = file && tokens ? withTokenDiff(file, tokens) : file && tokenQuery.isLoading ? withoutMarks(file) : file;
  const isColoured = useIsColoured(sinceDiff ?? shown);
  // Where the code scrolls: for the sticky scope lines and the pane width: where the code scrolls.
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const containerRef = useStableCallback((node: HTMLElement | null) => {
    node?.setAttribute("data-diff-scroll", "");
    node?.setAttribute("data-ruled", "");
    setScroller(node);
  });
  // The keys that switch to split view ask whether it fits (doesSplitFit), so the store hears it too.
  const twoColumns = usePaneWide(scroller, SPLIT_MIN, setSplitFits);
  // Toggle split is off while there is no room for it; without a diff on screen it is the choice's.
  useEffect(() => () => setSplitFits(true), []);
  const options = {
    theme: { dark: darkTheme, light: lightTheme },
    themeType: scheme,
    // Focus mode reads one column: unified, whatever you chose for the review.
    diffStyle: twoColumns && !focus ? style : ("unified" as const),
    itemMetrics: metrics,
    preferredHighlighter: HIGHLIGHTER,
    expandUnchanged: full,
    diffIndicators: prefs.indicators,
    lineDiffType: lineDiffOf(prefs.inlineChanges),
    overflow: prefs.wrap ? ("wrap" as const) : ("scroll" as const),
    hunkSeparators: "line-info-basic" as const,
    disableFileHeader: true,
    enableGutterUtility: true,
    enableLineSelection: true,
    controlledSelection: true,
    lineHoverHighlight: "number" as const,
    unsafeCSS: DIFF_CSS,
    onLineSelected: (range: SelectedLineRange | null) => {
      if (range) review.setSelection(toPoint(range.side, range.start), toPoint(range.endSide ?? range.side, range.end));
      else quietCursor();
    },
    onGutterUtilityClick: (range: SelectedLineRange) => {
      review.setSelection(toPoint(range.side, range.start), toPoint(range.endSide ?? range.side, range.end));
      draftsService.startComment();
    },
    onTokenEnter: (t: TokenEventBase | DiffTokenEventBaseProps, e: PointerEvent) => {
      if (!("side" in t)) return;
      const at = tokenAt(t.side, t.lineNumber);
      if (at) tokenLinks.enterToken(t.tokenElement, e, at, t.lineCharStart);
    },
    onTokenLeave: (t: TokenEventBase | DiffTokenEventBaseProps) => tokenLinks.leaveToken(t.tokenElement),
    onTokenClick: async (t: TokenEventBase | DiffTokenEventBaseProps, e: MouseEvent) => {
      if (!("side" in t) || !isLinkModifier(e)) return;
      e.preventDefault();
      const at = tokenAt(t.side, t.lineNumber);
      if (!at || openPackage(hover, t.tokenElement, at.path, t.lineCharStart)) return;
      if (!(await tokenLinks.isIdentifierAt(at, t.lineCharStart))) return;
      setState({ cursor: { side: t.side, line: t.lineNumber }, anchor: null });
      void lookups.lookUp("definition", { col: t.lineCharStart });
    },
  };

  const peekAt = useStore((s) => s.peek?.at);
  const suggesting = useStore((s) => s.suggesting);
  const asking = useStore((s) => s.asking);
  const asks = useStore((s) => s.asks);
  // Text dragged across lines selects those lines as it goes, so the rows light up under the drag.
  // Where it began is read once: the diff reuses a row scrolled away for another line, and the
  // browser's selection then begins in that one. A drag starts from nothing selected (the press
  // clears the selection), so the start is kept until the selection is gone.
  useEffect(() => {
    let began: Point | null = null;
    const follow = () => {
      for (const host of document.querySelectorAll("diffs-container")) {
        const inside = host.shadowRoot?.firstElementChild;
        const text = inside ? selectionOf(inside) : null;
        if (!text || text.isCollapsed) continue;
        const range = draggedRange(text);
        if (!range) return;
        if (!began) began = range[0];
        return review.setSelection(began, range[1]);
      }
      began = null;
    };
    document.addEventListener("selectionchange", follow);
    return () => document.removeEventListener("selectionchange", follow);
  }, [review]);
  // The diff draws only the rows near the screen, and the browser copies only what is drawn: a
  // selection that runs past them is copied from the diff's own lines, whole, in the order shown.
  // Its ends are the lines the drag selected as it went (`follow`): the browser lets go of where it
  // began once that row is scrolled away.
  useEffect(() => {
    const copy = (e: ClipboardEvent) => {
      for (const host of document.querySelectorAll("diffs-container")) {
        const inside = host.shadowRoot?.firstElementChild;
        const end = selectionEnd(inside ? selectionOf(inside) : null);
        if (!end) continue;
        const s = getState();
        const file = currentFileOf(s);
        const { anchor, cursor } = s;
        // Not the drag the lines were selected by: the browser's copy.
        if (!file || !anchor || cursor?.side !== end.side || cursor.line !== end.line) return;
        const column = s.style === "split" ? end.column : "both";
        const picked = rowsBetween(file, s.fullFiles.has(file.name), anchor, cursor, column);
        if (!picked || picked.every((r) => findRow(r.side, r.line))) return;
        e.preventDefault();
        e.clipboardData?.setData("text/plain", picked.map((r) => rowText(file, r)).join("\n"));
        return;
      }
    };
    document.addEventListener("copy", copy);
    return () => document.removeEventListener("copy", copy);
  }, []);

  const suggestingHere = suggesting && file && suggesting.path === file.name ? suggesting : null;
  // Always reject: the review's diff never changes; completeSuggestion keeps the edited lines.
  const onEditComplete = (event: FileDiffEditCompleteEvent<Meta, undefined>) => {
    void suggestions.completeSuggestion(event as FileDiffEditCompleteEvent<unknown, undefined>);
    return "reject" as const;
  };
  const threads = useStore((s) => (s.github?.status === "ready" ? s.github.threads : null));
  const otherBase = useStore(otherThanPullRequest);
  const checkNotes = useStore((s) => (s.github?.status === "ready" ? s.github.annotations : null));
  const outline = useOutline(file?.name, file?.prevName);
  const newText = useQuery({ ...fileQuery(rev, file?.name ?? "", file?.prevName), enabled: !!file }).data?.new;

  // What the last co-review said about this file short of a comment, on the lines it was about.
  const report = useStore((s) => s.data?.coreview ?? null);
  const notes = useMemo(() => {
    if (!file || !report) return [];
    const lines = new Set(rows(file).flatMap((r) => (r.side === "additions" ? [r.line] : [])));
    return coReviewNotesFor(report, file.name, (line) => lines.has(line));
  }, [file, report]);

  const annotations = useMemo<DiffLineAnnotation<Meta>[]>(() => {
    if (!file) return [];
    // Replies render inside their thread, not on their own.
    const list: DiffLineAnnotation<Meta>[] = (JSON.parse(draftsHere) as [string, Side, number][])
      .filter(([id]) => id !== suggestingHere?.draftId)
      .map(([id, side, end]) => ({ side, lineNumber: end, metadata: { id } }));
    if (suggestingHere)
      list.push({ side: "additions", lineNumber: suggestingHere.end, metadata: { suggesting: true } });
    const askPath = asking?.side === "deletions" ? (file.prevName ?? file.name) : file.name;
    if (asking && asking.path === askPath)
      list.push({ side: asking.side, lineNumber: asking.end, metadata: { asking: true } });
    // Earlier conversations with Claude, folded under their lines (the open one shows in full).
    for (const t of asks) {
      if (t.outdated) continue; // its lines are gone; it stays in the AI panel
      const path = t.side === "deletions" ? (file.prevName ?? file.name) : file.name;
      if (t.path !== path) continue;
      const open = asking && asking.side === t.side && asking.start === t.start && asking.end === t.end;
      if (!open) list.push({ side: t.side, lineNumber: t.end, metadata: { ask: t.id } });
    }
    for (const t of threads ?? []) {
      if (t.path !== file.name) continue;
      // File-level and outdated threads sit above the first change.
      // A removed line is numbered in the pull request's own base: on another, it isn't that line.
      const here = t.side === "additions" || !otherBase;
      const placed = t.line !== null && !t.outdated && t.subject === "line" && here;
      list.push({
        side: placed ? t.side : "additions",
        lineNumber: placed ? (t.line ?? 0) : 0,
        metadata: { thread: t.id },
      });
    }
    // What CI said about lines of this file (on the PR's head commit, so the new side).
    for (const a of checkNotes ?? [])
      if (a.path === file.name) list.push({ side: "additions", lineNumber: a.end, metadata: { ci: a.id } });
    for (const [i, n] of notes.entries()) list.push({ side: "additions", lineNumber: n.line, metadata: { note: i } });
    if (peekAt) list.push({ side: peekAt.side, lineNumber: peekAt.line, metadata: { peek: true } });
    return list;
  }, [draftsHere, file, peekAt, threads, otherBase, checkNotes, suggestingHere, asking, asks, notes]);

  const selected = useMemo<SelectedLineRange | null>(() => {
    if (!cursor || quiet || suggestingHere) return null; // the editor owns the selection while suggesting
    const from = anchor ?? cursor;
    return { start: from.line, side: from.side, end: cursor.line, endSide: cursor.side };
  }, [cursor, anchor, quiet, suggestingHere]);

  useEffect(() => {
    if (!scroller) return;
    const following = followScroll(scroller);
    return () => following.dispose();
  }, [scroller]);

  // A click anywhere quiets the cursor line, and one on code moves it there, still undrawn: c and
  // the lookups act on the line you clicked last. A right click, and the click that picks a menu's row
  // or closes it, keep the lines selected; a line number's own click says what is selected
  // (onLineSelected), and quieting the line under it would lose that click.
  useEffect(() => {
    const quieting = onDom(document, "pointerdown", (e) => {
      if (isOnNumber(e) || isAboutCursor(e) || opensMenu(e) || document.querySelector("[role=menu]")) return;
      const at = lineOf(e);
      if (at) restCursor(at);
      else quietCursor();
    });
    // Control-click on a Mac opens the menu, but Pierre takes it as a click that selects the line.
    const menuing = onDom(document, "pointerdown", (e) => opensMenu(e) && isOnNumber(e) && e.stopPropagation(), true);
    return () => {
      quieting.dispose();
      menuing.dispose();
    };
  }, []);

  // The cursor is brought into view when it moves, or when its line comes in. A reload that brings
  // the same file anew leaves you where you are: CodeView keeps the lines on screen in place.
  const revealed = useRef<{ path: string; cursor: Point; isIn: boolean } | null>(null);
  useLayoutEffect(() => {
    if (!cursor || !file) return;
    const last = revealed.current;
    const s = getState();
    const isIn = rowIndexOf(rows(file, s.fullFiles.has(file.name)), cursor) !== -1;
    revealed.current = { path: file.name, cursor, isIn };
    const stays = last?.path === file.name && last.isIn && (last.cursor === cursor || cursor === s.quietCursor);
    // Before the paint, so the file is never seen at another place first; and once React is done with
    // this draw, because CodeView draws the comments of the lines it scrolls to through React.
    if (!stays) queueMicrotask(() => revealIn(codeView.current, file.name, cursor.line, cursor.side));
  }, [cursor, file]);
  usePagedCode(codeView, file?.name);

  // A comment on the whole file is above its first line, which isn't drawn from further down.
  const goneTo = useStore((s) => s.shown);
  useEffect(() => {
    const draft = goneTo && getState().drafts.find((d) => d.id === goneTo.id);
    if (draft && draft.start === 0 && draft.path === file?.name) scroller?.scrollTo({ top: 0 });
  }, [goneTo, file?.name, scroller]);

  const renderAnnotation = (a: DiffLineAnnotation<Meta>) =>
    "asking" in a.metadata ? (
      <AskAnnotation />
    ) : "ask" in a.metadata ? (
      <AskChip id={a.metadata.ask} />
    ) : "suggesting" in a.metadata ? (
      <SuggestingBar />
    ) : "peek" in a.metadata ? (
      <MessageSlot>
        <PeekAnnotation />
      </MessageSlot>
    ) : "ci" in a.metadata ? (
      <CheckAnnotationRow id={a.metadata.ci} />
    ) : "note" in a.metadata ? (
      notes[a.metadata.note] ? (
        <CoReviewNoteRow note={notes[a.metadata.note]} />
      ) : null
    ) : "thread" in a.metadata ? (
      <ThreadAnnotation id={a.metadata.thread} />
    ) : (
      <DraftAnnotation id={a.metadata.id} />
    );

  // Stable for CodeView, as Pierre asks of every callback it's handed.
  const renderItemAnnotation = useStableCallback(
    (annotation: DiffLineAnnotation<Meta> | { lineNumber: number }, _source: unknown, item: { type: string }) =>
      item.type === "diff" ? renderAnnotation(annotation as DiffLineAnnotation<Meta>) : null,
  );
  const onItemEditComplete = useStableCallback((event: unknown) =>
    onEditComplete(event as FileDiffEditCompleteEvent<Meta, undefined>),
  );

  const items = useMemo<CodeViewDiffItem<Meta>[]>(
    () =>
      file
        ? [
            {
              id: file.name,
              type: "diff",
              version: nextDiffVersion(),
              fileDiff: sinceDiff ?? shown ?? file,
              // Since you viewed, the old side is your viewed copy, not the base: only new-side notes fit.
              annotations: sinceDiff ? annotations.filter((a) => a.side === "additions") : annotations,
              edit: !!suggestingHere && !suggestingHere.ending,
            },
          ]
        : [],
    [file, shown, sinceDiff, annotations, suggestingHere],
  );

  if (!file) return null;
  const { add, del } = stats(sinceDiff ?? file); // the counts follow the view
  // A big review's file whose lines are still on their way: only its header and counts are here.
  const isComing = !sinceDiff && !file.hunks.length && add + del > 0;
  const image = isImage(file.name);
  // A rename says so: "Moved" when only the folder changed.
  const from = file.prevName && file.prevName !== file.name ? file.prevName : null;
  const moved = !!from && basename(from) === basename(file.name);
  // A binary, an empty file, a rename or a permission: there are no lines to draw, on either side.
  const lineless = !image && !sinceDiff && !file.hunks.length && !isComing && !(full && file.type === "rename-pure");
  const layoutShown =
    focus || lineless || (image && !hasPixelDiff(file))
      ? "hidden"
      : image
        ? "flex"
        : "flex @max-[43.75rem]/pane:hidden";
  // Which function or class the cursor is in, from the side it's on.
  const scope = cursor
    ? enclosingSymbolsOf(cursor.side === "additions" ? outline?.new : outline?.old, cursor.line).slice(-2)
    : [];

  return (
    <main className="@container/pane flex min-w-0 flex-1 flex-col bg-page">
      <header
        className={`relative z-20 flex h-9 shrink-0 items-center gap-2 shadow-hairline-b ${
          // In focus mode its ends line up with the code's column.
          focus ? "px-[max(0.75rem,calc((100%-60rem)/2))]" : "pr-1.5 pl-3"
        }`}
      >
        <FilePath path={file.name} previous={from && !moved && !lineless ? basename(from) : undefined} scope={scope} />
        {from ? (
          <Chip tone="accent" title={`Was ${from}`} className="@max-lg/pane:hidden">
            {moved ? "Moved" : "Renamed"}
          </Chip>
        ) : null}
        {/* The title bar has it, and focus mode has no title bar. */}
        {focus ? <StaleBar /> : null}

        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          {/* Not after the path: the name of what the cursor is in ends it, and changes as you move. */}
          {image || lineless ? null : (
            <LineCounts add={add} del={del} className="pr-1.5 text-caption @max-lg/pane:hidden" />
          )}
          <ChangeStepper file={file} full={full} />
          {changedSince ? (
            <span className="flex @max-md/pane:hidden">
              <TextSegmented
                label="Which changes"
                value={sinceOn ? "since" : "all"}
                onChange={(v) => setState({ sinceViewed: v === "since" ? file.name : null })}
                options={[
                  { value: "all", label: <Wide short="All">All changes</Wide> },
                  { value: "since", label: <Wide short="Since viewed">Since you viewed</Wide> },
                ]}
              />
            </span>
          ) : null}
          {/* Too narrow for two columns, the diff is unified whatever the choice, so the choice hides. A picture keeps its own. */}
          <span className={layoutShown}>
            {hasPixelDiff(file) ? (
              <Segmented
                size="sm"
                label="Picture layout"
                value={imageDiff ? "diff" : style}
                options={IMAGE_OPTIONS}
                onChange={(v) => (v === "diff" ? layout.showImageDiff(true) : layout.setDiffStyle(v))}
              />
            ) : (
              <Segmented
                size="sm"
                label="Diff layout"
                value={style}
                options={STYLE_OPTIONS}
                onChange={(v) => v !== style && layout.toggleDiffStyle()}
              />
            )}
          </span>
          <FileActions file={file} full={full} image={image} />
          <Tooltip label={viewed ? "Mark as not viewed" : "Mark as viewed"} keys="v">
            <Toggle
              // One box per file: the last file's mark would fade out on the next.
              key={file.name}
              pressed={viewed}
              onPressedChange={() => viewedMarks.toggleCurrentFileViewed()}
              className="group/viewed flex h-6 items-center gap-1.5 rounded-control px-1.5 text-caption font-medium text-ink-2 active:scale-97 hover:bg-hover hover:text-ink data-pressed:text-green-ink"
            >
              <span
                aria-hidden
                className="flex size-3.5 items-center justify-center rounded-chip inset-ring inset-ring-ink-3 group-data-pressed/viewed:bg-green group-data-pressed/viewed:text-page group-data-pressed/viewed:inset-ring-0"
              >
                {viewed ? <Check width={12} height={12} weight="bold" /> : null}
              </span>
              <span className="@max-xl/pane:sr-only">Viewed</span>
            </Toggle>
          </Tooltip>
        </div>
      </header>
      <FindingsBar />
      {/* Focus mode keeps the code to a column a line can be read across. Its own layer: the ruler in it
          stays under the lines of the header and of the pane beside. */}
      <div
        className={`relative isolate min-h-0 flex-1 ${focus ? "mx-auto w-full max-w-[60rem] shadow-hairline-x" : ""}`}
      >
        {image ? (
          <div className="h-full overflow-auto overscroll-none" data-diff-scroll="">
            <ImageDiff file={file} layout={style} diff={imageDiff} />
          </div>
        ) : lineless ? (
          <NoLines key={file.name} file={file} />
        ) : (
          <RightClick resolve={(target) => lineMenu(target, services)} className="relative h-full pr-3.5">
            <StickyScope
              // Measured afresh in each layout: the new side starts elsewhere in one column than in two.
              key={options.diffStyle}
              scroller={scroller}
              path={file.name}
              symbols={sinceOn ? null : outline?.new}
              source={newText}
              onJump={(sym) => void navigation.revealSymbol(sym, "additions")}
            />
            <ChangeRuler
              view={codeView}
              scroller={scroller}
              file={sinceDiff ?? shown ?? file}
              notes={items[0]?.annotations ?? []}
            />
            <CodeView<Meta, undefined>
              ref={codeView}
              // Unseen, not hidden: what is written in it keeps the focus it was given.
              className={isColoured ? CODE_SCROLL : `${CODE_SCROLL} opacity-0`}
              containerRef={containerRef}
              items={items}
              options={options}
              renderAnnotation={renderItemAnnotation}
              selectedLines={selected ? { id: file.name, range: selected } : null}
              onItemEditComplete={onItemEditComplete}
            />
            {isComing ? (
              <output className="coming absolute inset-x-0 top-0 flex items-center gap-2 px-4 py-3 text-body text-ink-3">
                <Spinner />
                Loading {basename(file.name)}
              </output>
            ) : null}
          </RightClick>
        )}
        <SelectionBar />
      </div>
      {focus ? <FocusBar /> : null}
    </main>
  );
}
