import type { FileDiffMetadata } from "@pierre/diffs";
import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { fileSizesQuery } from "../platform/query";
import { useStore } from "../platform/state";
import { ArrowRight } from "../ui/icons";
import { fileSize } from "../ui/size";
import { fileFacts, pathChange } from "./fileFacts";

/**
 * A change with no lines to draw (a binary, a rename, an empty file, a permission): what it did,
 * and each thing that is not as it was, before and after.
 */
export function NoLines({ file }: { file: FileDiffMetadata }) {
  const { title, isBinary, from, runs } = fileFacts(file);
  const path = from ? pathChange(from, file.name) : null;
  return (
    <div className="@container/facts h-full overflow-auto overscroll-none px-3 pt-4 pb-10">
      <h2 className="text-title font-semibold text-ink">{title}</h2>
      <dl className="mt-3 grid max-w-3xl gap-y-2.5 text-body">
        {path ? (
          <Fact name="Path">
            <Path parts={path.from} tone="bg-red-tint text-red-ink" />
            <Path parts={path.to} tone="bg-green-tint text-green-ink" />
          </Fact>
        ) : null}
        {isBinary ? <Size file={file} /> : null}
        {runs ? (
          <Fact name="Runs as a program">
            <span className="text-ink-3">{runs.before ? "Yes" : "No"}</span>
            <span className="text-ink">{runs.after ? "Yes" : "No"}</span>
          </Fact>
        ) : null}
      </dl>
    </div>
  );
}

/** One thing that changed: as it was, and as it is. */
function Fact({ name, children }: { name: string; children: [ReactNode, ReactNode] }) {
  return (
    <div className="grid grid-cols-[9rem_minmax(0,1fr)] items-baseline gap-x-3 @max-md/facts:grid-cols-1">
      <dt className="text-ink-3">{name}</dt>
      <dd className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        {children[0]}
        <ArrowRight width={12} height={12} aria-label="now" className="shrink-0 text-ink-3" />
        {children[1]}
      </dd>
    </div>
  );
}

function Path({ parts: [head, changed, tail], tone }: { parts: string[]; tone: string }) {
  return (
    <span className="min-w-0 font-mono text-caption wrap-anywhere text-ink-2">
      {head}
      {changed ? <span className={`rounded-chip px-0.5 ${tone}`}>{changed}</span> : null}
      {tail}
    </span>
  );
}

/** Both sizes to one scale, so how much it grew or shrank is seen before it is read. */
function Size({ file }: { file: FileDiffMetadata }) {
  const rev = useStore((s) => s.rev);
  const { data, error } = useQuery(fileSizesQuery(rev, file.name, file.prevName));
  if (error) return null;
  const sides = [
    { name: "Before", size: file.type === "new" ? null : data?.old, tone: "bg-red" },
    { name: "After", size: file.type === "deleted" ? null : data?.new, tone: "bg-green" },
  ].filter((s) => s.size !== null);
  const most = Math.max(1, ...sides.map((s) => s.size ?? 0));
  const by = data?.old && data.new ? data.new - data.old : 0;
  return (
    <div className="grid grid-cols-[9rem_minmax(0,1fr)] gap-x-3 @max-md/facts:grid-cols-1">
      <dt className="text-ink-3">Size</dt>
      <dd className="grid grid-cols-[auto_4.5rem_minmax(0,14rem)_auto] items-center justify-start gap-x-3 tabular-nums">
        {sides.map((s, i) => (
          <div key={s.name} className="contents">
            <span className="text-caption text-ink-3">{sides.length > 1 ? s.name : ""}</span>
            <span className="text-right text-ink">{s.size === undefined ? "" : fileSize(s.size ?? 0)}</span>
            <span aria-hidden className="h-1">
              <span className={`block h-full ${s.tone}`} style={{ width: `${(100 * (s.size ?? 0)) / most}%` }} />
            </span>
            <span className="text-caption text-ink-3">
              {i && by ? `${by > 0 ? "+" : "−"}${fileSize(Math.abs(by))}` : ""}
            </span>
          </div>
        ))}
      </dd>
    </div>
  );
}
