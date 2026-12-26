import { type ReactNode, useState } from "react";
import { counted } from "~/shared/lib/words";
import { ChatBubble, WarningTriangle } from "~/ui/icons";
import { type ChangedFile, linesOf, type Part } from "../change-parts";

// The rows the reading list and the breakdown share. The Launchpad draws the breakdown, so nothing
// here may load the review.

/** What a list shows before it asks. */
export const MOST = 8;

/** The up and down keys go between rows; right opens one, left closes it. */
export function walkRows(e: React.KeyboardEvent<HTMLElement>) {
  const from = document.activeElement as HTMLElement;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-row]")];
  const at = rows.indexOf(from);
  if (at === -1 || !e.key.startsWith("Arrow")) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "ArrowUp" || e.key === "ArrowDown") rows[at + (e.key === "ArrowDown" ? 1 : -1)]?.focus();
  else if (from.ariaExpanded === String(e.key === "ArrowLeft")) from.click();
}

/** The first of a list, and the rest once asked for: never a row that stands for a single one. */
export function Some<T extends ChangedFile | Part>({
  of,
  most = MOST,
  noun,
  className,
  inset,
  children,
}: {
  of: T[];
  most?: number;
  noun: string;
  /** The look of the row that asks for the rest. */
  className: string;
  /** Where its words start. */
  inset?: string;
  children: (item: T) => ReactNode;
}) {
  const [all, setAll] = useState(false);
  const isLong = of.length > most + 1;
  const rest = of.slice(most);
  const lines = rest.reduce((n, x) => n + ("lines" in x ? x.lines : linesOf(x)), 0);
  return (
    <>
      {(isLong && !all ? of.slice(0, most) : of).map(children)}
      {isLong ? (
        <button type="button" data-row onClick={() => setAll(!all)} className={className}>
          <span className={inset}>
            {all ? "Show fewer" : `${counted(rest.length, `more ${noun}`)}, ${counted(lines, "line")}`}
          </span>
        </button>
      ) : null}
    </>
  );
}

/** What waits in a row besides its code: lines a check flagged, and comments. */
export function Marks({ files, className = "" }: { files: ChangedFile[]; className?: string }) {
  const flagged = files.reduce((n, f) => n + f.flagged, 0);
  const comments = files.reduce((n, f) => n + f.comments, 0);
  return (
    <span className={`flex items-center gap-2 text-caption tabular-nums ${className}`}>
      {flagged ? (
        <span title={`${counted(flagged, "line")} flagged by checks`} className="flex items-center gap-1 text-red-ink">
          <WarningTriangle width={12} height={12} />
          {flagged}
        </span>
      ) : null}
      {comments ? (
        <span title={counted(comments, "comment")} className="flex items-center gap-1 text-accent-ink">
          <ChatBubble width={12} height={12} weight="fill" />
          {comments}
        </span>
      ) : null}
    </span>
  );
}

/** What a row says of a file after its reasons: flagged lines, comments, and that you viewed it. */
export function factsOf(file: ChangedFile): string[] {
  return [
    ...(file.flagged ? [`${counted(file.flagged, "line")} flagged by checks`] : []),
    ...(file.comments ? [counted(file.comments, "comment")] : []),
    ...(file.viewed ? ["viewed"] : []),
  ];
}
