import type { ReactNode } from "react";
import { basename, dirname } from "./paths";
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
