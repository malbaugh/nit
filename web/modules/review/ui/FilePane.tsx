import type { CodeViewFileItem, DiffTokenEventBaseProps, TokenEventBase } from "@pierre/diffs";
import { CodeView, type CodeViewHandle, useStableCallback } from "@pierre/diffs/react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  CODE_SCROLL,
  createCounter,
  DIFF_CSS,
  hashText,
  revealIn,
  useCodeMetrics,
  usePagedCode,
} from "~/modules/diff/code-view";
import { namesakes } from "~/modules/diff/file-facts";
import { FilePath } from "~/modules/diff/ui/FileHeaderParts";
import { fileMenu } from "~/modules/diff/ui/line-menu";
import { StickyScope } from "~/modules/diff/ui/StickyScope";
import { HIGHLIGHTER } from "~/modules/highlight/ui/CodeBlock";
import { IHoverService } from "~/modules/symbols/hover-service";
import { ILookupService } from "~/modules/symbols/lookup-service";
import { useOutline } from "~/modules/symbols/outline-model";
import { openPackage } from "~/modules/symbols/packages";
import { ITokenLinkService, isLinkModifier } from "~/modules/symbols/token-link-service";
import { PeekAnnotation } from "~/modules/symbols/ui/Peek";
import { basename, folderOf } from "~/shared/lib/words";
import { allFilesQuery, fileQuery } from "~/shared/server/query";
import { useTheme } from "~/shared/services/theme-service";
import { useService, useServices } from "~/shared/state/service";
import { getState, setState, useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { EmptyState } from "~/ui/EmptyState";
import { ArrowLeft, Page, Xmark } from "~/ui/icons";
import { RightClick } from "~/ui/Menu";
import { Chip } from "~/ui/marks";
import { Kbd } from "~/ui/Tooltip";
import { enclosingSymbolsOf, INavigationService } from "../navigation-service";

type Peek = { peek: true };
/**
 * CodeView only updates a controlled item when its version changes. Each item a new version, page-wide: Pierre compares an item's version with the last it drew, which
 * can be from before this pane last mounted, so a counter per mount would repeat one.
 */
const nextFileVersion = createCounter();

/**
 * A file outside the review, opened from a definition or reference: read-only, with the same
 * navigation as the diff (⌘-click, gd, gr, the outline). ⌘[ or Esc goes back.
 */
export function FilePane() {
  const navigation = useService(INavigationService);
  const browse = useStore((s) => s.browse);
  const outline = useOutline(browse?.path, undefined, false);
  const rev = useStore((s) => s.rev);
  // Outside the review, so not in the diff the version comes from: read it again each time it
  // opens (what was cached shows meanwhile), or an edit made since would never show.
  const text = useQuery({ ...fileQuery(rev, browse?.path ?? ""), enabled: !!browse, staleTime: 0 });
  const contents = text.data?.new ?? null;
  useLineCount(browse?.path, contents);
  if (!browse) return null;
  // pnpm's store paths are unreadable; a dependency shows from its package name on.
  const dep = browse.path.lastIndexOf("node_modules/");
  const shown = dep === -1 ? browse.path : browse.path.slice(dep + "node_modules/".length);
  const scope = enclosingSymbolsOf(outline?.new, browse.line).slice(-2);
  return (
    <main className="@container/pane flex min-w-0 flex-1 flex-col bg-page">
      <header className="flex h-9 shrink-0 items-center gap-2 pr-1.5 pl-1.5 shadow-hairline-b">
        <IconButton label="Back" size="sm" action="back" onClick={() => navigation.goBack()}>
          <ArrowLeft />
        </IconButton>
        <FilePath path={shown} fullPath={browse.path} scope={scope} />
        <Chip className="@max-lg/pane:hidden">{dep === -1 ? "Not in this review" : "Dependency"}</Chip>
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          <span className="flex @max-xl/pane:hidden">
            <Kbd k="Esc" quiet />
          </span>
          <IconButton label="Back to the review" keys="Esc" onClick={() => navigation.goBack()}>
            <Xmark />
          </IconButton>
        </div>
      </header>
      <div className="relative min-h-0 flex-1">
        {contents !== null ? (
          <FileCode path={browse.path} line={browse.line} contents={contents} symbols={outline?.new} />
        ) : text.isSuccess ? (
          <MissingFile path={browse.path} />
        ) : (
          <p className="coming px-4 py-3 text-body text-ink-3">{text.error ? text.error.message : "Reading…"}</p>
        )}
      </div>
    </main>
  );
}

/** The file's length, for the line count shown with it. */
function useLineCount(path: string | undefined, contents: string | null) {
  useEffect(() => {
    if (!path || contents === null) return;
    // Counted, not split: a 30,000-line file would be copied into as many strings.
    let lines = 1;
    for (let i = contents.indexOf("\n"); i !== -1; i = contents.indexOf("\n", i + 1)) lines += 1;
    setState((s) => (s.browse?.path === path ? { browse: { ...s.browse, lines } } : {}));
  }, [path, contents]);
}

/** How Pierre draws the file, and what it does with a click on a name in it. */
function useFileOptions() {
  const lookups = useService(ILookupService);
  const hover = useService(IHoverService);
  const tokenLinks = useService(ITokenLinkService);
  const { darkThemeName, lightThemeName, resolvedColorScheme } = useTheme();
  const metrics = useCodeMetrics();
  const wrap = useStore((s) => s.prefs.wrap);
  return {
    theme: { dark: darkThemeName, light: lightThemeName },
    themeType: resolvedColorScheme,
    overflow: wrap ? ("wrap" as const) : ("scroll" as const),
    disableFileHeader: true,
    enableLineSelection: true,
    controlledSelection: true,
    itemMetrics: metrics,
    preferredHighlighter: HIGHLIGHTER,
    lineHoverHighlight: "number" as const,
    unsafeCSS: DIFF_CSS,
    onTokenEnter: (t: TokenEventBase | DiffTokenEventBaseProps, e: PointerEvent) => {
      const b = getState().browse;
      if (b)
        tokenLinks.enterToken(
          t.tokenElement,
          e,
          { path: b.path, side: "additions", line: t.lineNumber },
          t.lineCharStart,
        );
    },
    onTokenLeave: (t: TokenEventBase | DiffTokenEventBaseProps) => tokenLinks.leaveToken(t.tokenElement),
    onTokenClick: async (t: TokenEventBase | DiffTokenEventBaseProps, e: MouseEvent) => {
      const b = getState().browse;
      if (!b) return;
      setState({ browse: { ...b, line: t.lineNumber } });
      if (!isLinkModifier(e)) return;
      e.preventDefault();
      const at = { path: b.path, side: "additions" as const, line: t.lineNumber };
      if (openPackage(hover, t.tokenElement, at.path, t.lineCharStart)) return;
      if (!(await tokenLinks.isIdentifierAt(at, t.lineCharStart))) return;
      void lookups.lookUp("definition", { col: t.lineCharStart });
    },
  };
}

/** CodeView draws only the rows near the viewport: a 30,000-line file opens as fast as a small one. */
function FileCode({
  path,
  line,
  contents,
  symbols,
}: {
  path: string;
  line: number;
  contents: string;
  symbols: Parameters<typeof StickyScope>[0]["symbols"];
}) {
  const services = useServices();
  const navigation = useService(INavigationService);
  const peekLine = useStore((s) => s.peek?.at.line);
  const isSticky = useStore((s) => s.prefs.stickyScroll);
  const view = useRef<CodeViewHandle<Peek, undefined>>(null);
  const items = useMemo<CodeViewFileItem<Peek>[]>(
    () => [
      {
        id: path,
        type: "file",
        version: nextFileVersion(),
        // The highlight cache is keyed by this: a changed file must not reuse the old colouring.
        file: { name: path, contents, cacheKey: `${path}:${hashText(contents)}` },
        annotations: peekLine ? [{ lineNumber: peekLine, metadata: { peek: true } }] : [],
      },
    ],
    [path, contents, peekLine],
  );
  useEffect(() => {
    if (line) revealIn(view.current, path, line);
  }, [line, path]);
  usePagedCode(view, path);
  // A range dragged over the line numbers; it holds until the cursor line moves off its start.
  const [dragged, setDragged] = useState<{ start: number; end: number } | null>(null);
  const selected = line ? { id: path, range: dragged?.start === line ? dragged : { start: line, end: line } } : null;
  const options = {
    ...useFileOptions(),
    onLineSelected: (range: { start: number; end: number } | null) => {
      const b = getState().browse;
      if (!range || !b) return;
      const start = Math.min(range.start, range.end);
      setDragged({ start, end: Math.max(range.start, range.end) });
      setState({ browse: { ...b, line: start } });
    },
  };
  const renderPeek = useStableCallback(() => (
    <div className="px-2 py-1.5 font-sans">
      <PeekAnnotation />
    </div>
  ));
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const containerRef = useStableCallback((node: HTMLElement | null) => {
    node?.setAttribute("data-diff-scroll", "");
    setScroller(node);
  });
  return (
    <RightClick resolve={(target) => fileMenu(target, services, selected?.range ?? null)} className="relative h-full">
      {isSticky ? (
        <StickyScope
          scroller={scroller}
          path={path}
          symbols={symbols}
          source={contents}
          onJump={(sym) => void navigation.revealSymbol(sym, "additions")}
        />
      ) : null}
      <CodeView<Peek, undefined>
        key={path}
        ref={view}
        className={CODE_SCROLL}
        containerRef={containerRef}
        items={items}
        options={options}
        selectedLines={selected}
        renderAnnotation={renderPeek}
      />
    </RightClick>
  );
}

/** A link to a file this folder doesn't have: it often only moved, so what has its name is a click away. */
export function MissingFile({ path }: { path: string }) {
  const navigation = useService(INavigationService);
  const rev = useStore((s) => s.rev);
  const all = useQuery(allFilesQuery(rev));
  const found = namesakes(path, all.data ?? []);
  return (
    <EmptyState
      icon={<Page />}
      title={`${basename(path)} isn't here`}
      body="It was moved or deleted, or this branch never had it."
      actions={
        <Button tone="secondary" onClick={() => navigation.goBack()}>
          Back to the review
        </Button>
      }
    >
      {found.length ? (
        <section aria-label="Files with its name" className="-mx-2">
          <h2 className="px-2 pb-1 text-caption text-ink-3">With its name</h2>
          <ul>
            {found.map((p) => (
              <li key={p}>
                <button
                  type="button"
                  title={p}
                  onClick={() => navigation.openLocation({ path: p, line: 1 })}
                  className="flex h-8 w-full items-center gap-2 rounded-control px-2 text-left text-body outline-none hover:bg-hover focus-visible:shadow-focus-field"
                >
                  <span className="shrink-0 text-ink">{basename(p)}</span>
                  <span className="min-w-0 truncate text-caption text-ink-3">{folderOf(p)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </EmptyState>
  );
}
