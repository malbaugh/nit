import { count } from "../../ui/size";

/**
 * How much a commit changed: its lines, and a bar as long as they are beside the largest one's.
 * Every row's figures are as wide, so they stand in columns; a merge, with none, leaves them empty.
 */
export function ChangeSize({ add, del, most }: { add: number; del: number; most: number }) {
  const width = `${count(most).length + 1}ch`;
  return (
    <span className="flex shrink-0 items-center gap-2 text-caption tabular-nums">
      <span className="text-right text-green-ink" style={{ width }}>
        {add ? `+${count(add)}` : null}
      </span>
      <span className="text-right text-red-ink" style={{ width }}>
        {del ? `−${count(del)}` : null}
      </span>
      <span aria-hidden data-bar className="w-20 pl-1">
        <span className="flex h-1.5 gap-0.5" style={{ width: `${Math.sqrt((add + del) / most) * 100}%` }}>
          {add ? <span className="min-w-0.5 bg-green" style={{ flexGrow: add }} /> : null}
          {del ? <span className="min-w-0.5 bg-red" style={{ flexGrow: del }} /> : null}
        </span>
      </span>
    </span>
  );
}
