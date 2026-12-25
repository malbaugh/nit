import type { ReactNode } from "react";

/** How many characters before the first match stay when a line is cut to show it. */
const LEAD = 18;

/** The first word that starts from `at` on, so a cut line never begins inside one; `end` when none does. */
function wordStart(text: string, at: number, end: number) {
  const word = /(?<![\w$])[\w$]/g;
  word.lastIndex = at;
  return Math.min(word.exec(text)?.index ?? end, end);
}

/**
 * One line of code in a list, its matches marked: without its indent, and cut on the left when the
 * first match would be out of a narrow list's sight.
 */
export function MatchedLine({ text, ranges }: { text: string; ranges: readonly (readonly [number, number])[] }) {
  const indent = text.length - text.trimStart().length;
  const first = ranges[0]?.[0] ?? indent;
  const from = first - indent > LEAD ? wordStart(text, first - LEAD, first) : indent;
  const parts: ReactNode[] = [];
  let at = from;
  for (const [a, b] of ranges) {
    if (a < at) continue;
    parts.push(text.slice(at, a));
    parts.push(
      <mark key={a} className="rounded-chip bg-orange-tint text-ink">
        {text.slice(a, b)}
      </mark>,
    );
    at = b;
  }
  parts.push(text.slice(at, at + 200));
  return (
    <span className="min-w-0 flex-1 truncate font-mono text-caption">
      {from > indent ? "…" : null}
      {parts}
    </span>
  );
}
