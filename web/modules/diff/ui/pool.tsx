import type { FileDiffMetadata } from "@pierre/diffs";
import {
  EditProvider,
  FileDiff,
  useWorkerPool,
  WorkerPoolContextProvider,
  type WorkerPoolOptions,
} from "@pierre/diffs/react";
import DiffWorker from "@pierre/diffs/worker/worker.js?worker";
import { type ReactNode, useEffect, useState } from "react";
import { ISuggestionService } from "~/modules/comments/suggestion-service";
import { HIGHLIGHTER, loadHighlighting } from "~/modules/highlight/ui/CodeBlock";
import { HIGHLIGHT_AT_ONCE, lineDiffOf, withTokenDiff } from "~/modules/review/lines";
import { neighboursOf } from "~/modules/review/viewed-service";
import { settledWithin } from "~/shared/lib/async";
import { noop } from "~/shared/lib/lifecycle";
import { queryClient, tokenDiffQuery } from "~/shared/server/query";
import { useTheme } from "~/shared/services/theme-service";
import { useService } from "~/shared/state/service";
import { getState, type Style, useStore } from "~/shared/state/state";
import { DIFF_CSS } from "../code-view";

// Pierre's worker from source, bundled by Vite, so nit's patch to Pierre reaches it too.
/**
 * Highlighting for every diff and file view. Pierre's recommended setup: Highlights on the
 * main thread for anything up to 100k characters (about 2ms), a worker for bigger files so a
 * 300 KB file paints plain text at once instead of blocking ~60ms. Results are cached by the
 * diff's cacheKey, so going back to a file is instant.
 */
const POOL: WorkerPoolOptions = {
  workerFactory: () => new DiffWorker(),
  poolSize: 2,
  // Highlights beats a worker round trip on anything this size; Shiki stays in the workers.
  ...(HIGHLIGHTER === "highlights" ? { mainThreadMaxCharacters: HIGHLIGHT_AT_ONCE } : {}),
};

/** The pool owns the theme and how changed words are marked; this keeps it on what you chose. */
function ThemeSync() {
  const pool = useWorkerPool();
  const { darkThemeName: dark, lightThemeName: light } = useTheme();
  const lineDiffType = useStore((s) => lineDiffOf(s.prefs.inlineChanges));
  useEffect(() => {
    void pool?.setRenderOptions({ theme: { dark, light }, lineDiffType });
  }, [pool, dark, light, lineDiffType]);
  // Another theme's colours load as it is picked, so a file is highlighted in them on its first paint.
  useEffect(() => {
    void loadHighlighting({ dark, light });
  }, [dark, light]);
  return null;
}

/**
 * The open file, when it is under another page, and those j, k and v open next, highlighted ahead
 * where they are big enough for a worker: opened before that, one is plain text until it answers.
 */
function HighlightAhead() {
  const pool = useWorkerPool();
  const { darkThemeName: dark, lightThemeName: light } = useTheme();
  const files = useStore((s) => s.files);
  const current = useStore((s) => s.current);
  const rev = useStore((s) => s.rev);
  const syntax = useStore((s) => s.prefs.inlineChanges === "syntax");
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new theme's colours are highlighted ahead too
  useEffect(() => {
    if (!pool) return;
    for (const i of [current, ...neighboursOf(current, getState())]) {
      const file = files[i];
      if (!file || file.isPartial || pool.shouldHighlightOnMainThread(file)) continue;
      const drawn = async () => {
        const tokens = syntax
          ? await queryClient.query({ ...tokenDiffQuery(rev, file.name), staleTime: "static" }).catch(() => null)
          : null;
        await pool.primeDiffHighlightCache(tokens ? withTokenDiff(file, tokens) : file);
      };
      drawn().catch(noop); // highlighted when it's opened, as before
    }
  }, [pool, files, current, rev, syntax, dark, light]);
  return null;
}

/** The longest a big file's colours hold it back. */
const COLOURS_WAIT_MS = 150;

/**
 * Whether to show the file just opened: a big one, coloured in a worker, would be plain text for a
 * few frames first. Once it has shown it stays, whatever is highlighted anew.
 */
export function useIsColoured(diff: FileDiffMetadata | null): boolean {
  const pool = useWorkerPool();
  const name = diff?.name ?? null;
  const [shown, setShown] = useState<string | null>(null);
  const isAwaited =
    shown !== name &&
    !!pool &&
    !!diff?.cacheKey &&
    !diff.isPartial &&
    !pool.shouldHighlightOnMainThread(diff) &&
    !pool.getDiffResultCache(diff);
  if (!isAwaited && shown !== name) setShown(name);
  useEffect(() => {
    if (!isAwaited || !pool || !diff) return;
    let isStill = true;
    void settledWithin([pool.primeDiffHighlightCache(diff)], COLOURS_WAIT_MS).then(() => isStill && setShown(name));
    return () => {
      isStill = false;
    };
  }, [isAwaited, pool, diff, name]);
  return !isAwaited;
}

export function HighlightPool({ children }: { children: ReactNode }) {
  const { darkThemeName: dark, lightThemeName: light } = useTheme();
  return (
    <WorkerPoolContextProvider
      poolOptions={POOL}
      highlighterOptions={{
        theme: { dark, light },
        preferredHighlighter: HIGHLIGHTER,
        lineDiffType: lineDiffOf(getState().prefs.inlineChanges),
        // ⌘-click and link hover need per-token elements.
        useTokenTransformer: true,
      }}
    >
      <ThemeSync />
      <HighlightAhead />
      {children}
    </WorkerPoolContextProvider>
  );
}

/**
 * What a page that draws code needs around it: the highlighting pool and editing a suggestion
 * in place. Only the review and Settings mount it, so the Launchpad starts no highlighting
 * workers it would never use.
 */
export function CodeProviders({ children }: { children: ReactNode }) {
  const suggestions = useService(ISuggestionService);
  return (
    <HighlightPool>
      <EditProvider createEditor={suggestions.createEditor}>{children}</EditProvider>
    </HighlightPool>
  );
}

type Theme = Pick<ReturnType<typeof useTheme>, "darkThemeName" | "lightThemeName" | "resolvedColorScheme">;

/** How a change shown inside something else is drawn: in the review's own colours, with no file header. */
export const plainDiffOptions = ({ darkThemeName, lightThemeName, resolvedColorScheme }: Theme, diffStyle: Style) => ({
  theme: { dark: darkThemeName, light: lightThemeName },
  themeType: resolvedColorScheme,
  diffStyle,
  preferredHighlighter: HIGHLIGHTER,
  diffIndicators: "bars" as const,
  lineDiffType: "word-alt" as const,
  hunkSeparators: "line-info-basic" as const,
  disableFileHeader: true,
  unsafeCSS: DIFF_CSS,
});

/** A change in one column, in the review's own colours, with nothing around it: one shown inside something else. */
export function PlainDiff({ diff }: { diff: FileDiffMetadata }) {
  return <FileDiff fileDiff={diff} options={plainDiffOptions(useTheme(), "unified")} />;
}
