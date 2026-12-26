import {
  canUseWASM,
  type DiffsHighlighter,
  getFiletypeFromFileName,
  getHighlighterIfLoaded,
  getSharedHighlighter,
  preloadHighlighter,
  registerCustomTheme,
  type SupportedLanguages,
} from "@pierre/diffs";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { noop } from "~/shared/lib/lifecycle";
import { FIXED } from "~/shared/server/query";
import { editorTheme, toHighlighterTheme } from "~/shared/services/editor-themes";
import { editorThemes, useTheme } from "~/shared/services/theme-service";
import { ZINC_THEMES } from "~/shared/services/zinc-themes";

// The highlighter resolves a theme by its name, so nit's and your editor's are registered beside its own.
for (const theme of ZINC_THEMES) {
  registerCustomTheme(theme.name, async () => toHighlighterTheme(theme) as never, "zed");
  registerCustomTheme(theme.name, async () => theme as never, "textmate");
}
for (const { name } of editorThemes()) {
  registerCustomTheme(name, async () => toHighlighterTheme(await editorTheme(name)) as never, "zed");
  registerCustomTheme(name, () => editorTheme(name) as never, "textmate");
}

type Themes = { dark: string; light: string };

/**
 * Pierre's Highlights engine (WebAssembly lexers, synchronous) for every code view. Shiki JS
 * blocked the main thread 70–270ms per file switch; Highlights brought that to zero. One
 * engine per page: Pierre refuses to mix them. Highlights needs WebAssembly with SIMD; where a
 * browser lacks it (or blocks it), Shiki JS takes over without its grammars (the build leaves
 * them out), so code shows as plain text.
 */
export const HIGHLIGHTER = canUseWASM() ? ("highlights" as const) : ("shiki-js" as const);

/** Loads the engine and these themes. Its languages come with it, so from then on a block is highlighted as it is drawn. */
export const loadHighlighting = (themes: Themes) =>
  preloadHighlighter({
    themes: [themes.dark, themes.light],
    langs: [],
    preferredHighlighter: HIGHLIGHTER,
  }).catch(noop);

export const langFor = (path: string) => getFiletypeFromFileName(path) ?? "";

const toHtml = (h: DiffsHighlighter, source: string, lang: string, themes: Themes) =>
  h.codeToHtml(source, { lang, themes, defaultColor: false });

/** The highlighted block, when its language and themes are loaded already. */
function highlightNow(source: string, lang: string, themes: Themes) {
  const h = getHighlighterIfLoaded({ theme: themes, lang: lang as SupportedLanguages });
  return h && toHtml(h, source, lang, themes);
}

/**
 * Highlights with the same themes as the diff; unknown languages fall back to plain text. Kept by
 * Query, so a block seen again is drawn at once and blocks nobody shows are let go. A new block in
 * a language already loaded is drawn highlighted the first time too, not plain and then again.
 */
const highlightQuery = (source: string, lang: string, themes: Themes) =>
  queryOptions({
    queryKey: ["highlight", themes.dark, themes.light, lang, source],
    queryFn: () =>
      getSharedHighlighter({
        themes: [themes.dark, themes.light],
        langs: [lang as SupportedLanguages],
        preferredHighlighter: HIGHLIGHTER,
      })
        .then((h) => toHtml(h, source, lang, themes))
        .catch((e: unknown) => {
          console.warn(`nit: could not highlight ${lang}`, e);
          return null;
        }),
    initialData: () => highlightNow(source, lang, themes),
    // Another theme was picked: the block keeps its colours until that one's have loaded.
    placeholderData: (was, from) => (from?.queryKey[3] === lang && from.queryKey[4] === source ? was : undefined),
    ...FIXED,
  });

/** A highlighted code block. With `startLine`, lines are numbered from it. */
export function CodeBlock({
  source,
  lang,
  startLine,
  mark,
}: {
  source: string;
  lang: string;
  startLine?: number;
  /** A line number (counted from startLine) to highlight. */
  mark?: number;
}) {
  const { darkThemeName: dark, lightThemeName: light } = useTheme();
  const html = useQuery({ ...highlightQuery(source, lang, { dark, light }), enabled: !!lang }).data;
  const numbered = startLine !== undefined;
  const style = numbered ? ({ counterReset: `line ${startLine - 1}` } as React.CSSProperties) : undefined;
  const cls = numbered ? "code-numbered" : undefined;
  // nth-child can't take a variable, so the marked line gets a rule scoped to this block.
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const nth = mark !== undefined ? mark - (startLine ?? 1) + 1 : 0;
  const markRule =
    nth > 0 ? (
      <style>{`[data-code="${id}"] .line:nth-child(${nth}){background-image:linear-gradient(var(--blue-tint),var(--blue-tint));box-shadow:inset 2px 0 0 var(--blue)}`}</style>
    ) : null;
  // Shiki escapes the source, so its HTML is safe to insert.
  if (html)
    return (
      <>
        {markRule}
        <div
          className={cls}
          style={style}
          data-code={id}
          // biome-ignore lint/security/noDangerouslySetInnerHtml: Shiki output; the source is escaped
          dangerouslySetInnerHTML={{ __html: html }}
        />
      </>
    );
  return (
    <>
      {markRule}
      <div className={cls} style={style} data-code={id}>
        <pre>
          <code>
            {source.split("\n").map((l, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: lines of one fixed block
              <span key={i} className="line">
                {l}
                {"\n"}
              </span>
            ))}
          </code>
        </pre>
      </div>
    </>
  );
}
