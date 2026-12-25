type RenderToHtml = typeof import("@pierre/words").renderToHtml;

const words: { renderToHtml: RenderToHtml | null } = { renderToHtml: null };

/**
 * Loads Words, the Markdown parser. Every page waits for it with its own code (router.tsx), so text
 * is never drawn as written and then again formatted. It's WebAssembly: a browser that refuses it
 * (Safari in Lockdown Mode) still gets the page, with Markdown as written.
 */
export const loadWords = () =>
  import("@pierre/words").then(
    (m) => {
      words.renderToHtml = m.renderToHtml;
    },
    (e: unknown) => console.warn("nit: Markdown shows as written, its parser didn't load", e),
  );

/** `source` as HTML, or null without the parser. */
export function wordsHtml(source: string, incomplete = false) {
  // Words answers with bytes in its own memory, which the next render writes over: read them now.
  return words.renderToHtml && new TextDecoder().decode(words.renderToHtml(source, { incomplete }));
}

/** The languages of a Markdown text's code blocks, as they are named there. */
export const fencedLanguages = (source: string) => [
  ...new Set([...source.matchAll(/^\s*(?:```|~~~)([\w+#-]+)/gm)].map((m) => m[1])),
];
