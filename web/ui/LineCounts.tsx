import type { CSSProperties } from "react";
import { count } from "./size";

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
