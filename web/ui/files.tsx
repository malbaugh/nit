import type { CSSProperties, ReactNode } from "react";
import { Tooltip } from "./Tooltip";

/** The file a list's next rows are in: its name, then its folder, which gives way first. */
export function FileRow({
  path,
  count,
  isChanged = false,
  children,
}: {
  path: string;
  count: number;
  /** The review changes this file. */
  isChanged?: boolean;
  /** In place of the folder: where a file outside the repository comes from. */
  children?: ReactNode;
}) {
  return (
    <div className="flex h-7 items-center gap-1.5 px-3.5 text-caption" title={path}>
      <span className="min-w-0 truncate font-medium text-ink">{basename(path)}</span>
      <span className="min-w-0 flex-1 shrink-[999] truncate text-ink-3">
        {children ?? dirname(path).replace(/\/$/, "")}
      </span>
      {isChanged ? (
        <Tooltip label="Changed in this review">
          <span role="img" aria-label="Changed" className="size-1.5 shrink-0 rounded-full bg-orange" />
        </Tooltip>
      ) : null}
      <span className="shrink-0 text-ink-3 tabular-nums">{count}</span>
    </div>
  );
}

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

/** How many lines something adds and removes: a side with none is left out. */
export function LineCounts({
  add,
  del,
  className = "text-caption",
  removedStyle,
}: {
  add: number;
  del: number;
  className?: string;
  /** In a column of these, what lines their removed sides up. */
  removedStyle?: CSSProperties;
}) {
  return (
    <span className={`flex shrink-0 gap-1.5 whitespace-nowrap tabular-nums ${className}`}>
      {add ? <span className="text-green-ink">+{count(add)}</span> : null}
      {del || removedStyle ? (
        <span className="text-red-ink" style={removedStyle}>
          {del ? `−${count(del)}` : null}
        </span>
      ) : null}
    </span>
  );
}

/** A file's size, as short as it stays exact enough to compare: "82 B", "3.4 KB", "1.2 MB". */
export const fileSize = (bytes: number) =>
  bytes < 1024
    ? `${bytes} B`
    : bytes < 1024 * 1024
      ? `${(bytes / 1024).toFixed(1)} KB`
      : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** A number as nit writes every count: "20,000". */
export const count = (n: number) => n.toLocaleString("en");

/** A count where there is room for four characters: "999", "1.2k", "20k". */
export const shortCount = (n: number) => (n < 1000 ? String(n) : `${Number((n / 1000).toFixed(n < 9950 ? 1 : 0))}k`);

export const basename = (p: string) => p.slice(p.lastIndexOf("/") + 1);
export const dirname = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/") + 1) : "");
