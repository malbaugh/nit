import type { CommitRef } from "../../platform/types";
import { GitBranch, Tag } from "../../ui/icons";
import type { GraphRow } from "./commitGraph";

const LANE = 14;
const ROW = 28;
/** Past this many, the lines on the right are cut off rather than push the messages away. */
const MOST = 8;
const x = (lane: number) => LANE / 2 + lane * LANE;

export const graphWidth = (lanes: number) => Math.min(lanes, MOST) * LANE;

/** A line from one lane to another, straight down when they are the same. */
const bend = (from: number, y: number, to: number, end: number) =>
  from === to
    ? `M${x(from)} ${y}V${end}`
    : `M${x(from)} ${y}C${x(from)} ${(y + end) / 2} ${x(to)} ${(y + end) / 2} ${x(to)} ${end}`;

/**
 * A row's part of the graph: the lines by it and the commit on them. The branch's own line is in
 * your colour, the ones merged into it are grey. A merge is small: it holds nothing of its own.
 */
export function GraphCell({ row, lanes, isMerge }: { row: GraphRow; lanes: number; isMerge: boolean }) {
  const mid = ROW / 2;
  const tone = (lane: number) => (lane === 0 ? "stroke-accent-ink" : "stroke-line-strong");
  return (
    // biome-ignore lint/a11y/noSvgWithoutTitle: drawn beside the words it goes with
    <svg aria-hidden width={graphWidth(lanes)} height={ROW} className="shrink-0 fill-none stroke-[1.5]">
      {row.past.map((l) => (
        <path key={`past${l}`} d={bend(l, 0, l, ROW)} className={tone(l)} />
      ))}
      {row.into.map((l) => (
        <path key={`into${l}`} d={bend(l, 0, row.lane, mid)} className={tone(l)} />
      ))}
      {row.out.map((l) => (
        <path key={`out${l}`} d={bend(row.lane, mid, l, ROW)} className={tone(Math.max(l, row.lane))} />
      ))}
      <circle
        cx={x(row.lane)}
        cy={mid}
        r={isMerge ? 2.5 : 4}
        className={`${row.lane === 0 ? "stroke-accent-ink" : "stroke-ink-3"} ${
          isMerge
            ? row.lane === 0
              ? "fill-accent-ink"
              : "fill-ink-3"
            : "fill-page group-has-aria-current/commit:fill-accent-ink"
        }`}
      />
    </svg>
  );
}

/** Under the last commit: the lines come together at the base. */
export function GraphBase({ open, lanes }: { open: readonly number[]; lanes: number }) {
  const mid = ROW / 2;
  return (
    // biome-ignore lint/a11y/noSvgWithoutTitle: drawn beside the words it goes with
    <svg aria-hidden width={graphWidth(lanes)} height={ROW} className="shrink-0 fill-none stroke-[1.5]">
      {open.map((l) => (
        <path key={l} d={bend(l, 0, 0, mid)} className={l === 0 ? "stroke-accent-ink" : "stroke-line-strong"} />
      ))}
      <rect x={x(0) - 4} y={mid - 4} width={8} height={8} rx={2} className="fill-page stroke-ink-3" />
    </svg>
  );
}

/** A branch that is on its remote too, at the same commit, is said once. */
const labelsOf = (refs: readonly CommitRef[]) =>
  refs
    .filter((r) => r.at !== "remote" || !refs.some((h) => h.at === "here" && r.name.endsWith(`/${h.name}`)))
    .map((r) => ({
      ...r,
      isPushed: r.at === "here" && refs.some((o) => o.at === "remote" && o.name.endsWith(`/${r.name}`)),
    }));

/** The branches and tags on a commit, as labels beside its message. */
export function RefLabels({ refs }: { refs: readonly CommitRef[] }) {
  return labelsOf(refs).map((r) => (
    <span
      key={`${r.at}/${r.name}`}
      title={
        r.isPushed ? `${r.name}, here and on its remote` : r.at === "here" ? `${r.name}, on this computer` : r.name
      }
      className={`flex h-4.5 max-w-48 min-w-0 @max-lg/list:max-w-28 shrink-0 items-center gap-1 rounded-chip px-1.5 font-mono text-micro ${
        r.at === "here" ? "bg-accent-tint text-accent-ink" : "bg-field text-ink-2"
      }`}
    >
      {r.at === "tag" ? <Tag width={12} height={12} /> : <GitBranch width={12} height={12} />}
      <span className="truncate">{r.name}</span>
    </span>
  ));
}
