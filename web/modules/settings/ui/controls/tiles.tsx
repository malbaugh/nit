import type { ReactNode } from "react";
import { Plus } from "~/ui/icons";

/**
 * Things you have more than one of, each a tile you open: plugins, languages. As many to a row as
 * the page has room for, up to `most`. Hidden when a search leaves it no tile.
 */
export function TileGrid({ most, children }: { most: 2 | 3; children: ReactNode }) {
  return (
    <div
      className={`grid grid-cols-1 gap-2 @[560px]/page:grid-cols-2 ${most === 3 ? "@[760px]/page:grid-cols-3" : ""} [&:not(:has([data-row]))]:hidden`}
    >
      {children}
    </div>
  );
}

/**
 * A tile's surface: raised a step from the page by an inset line that darkens under the pointer.
 * The tile's own button (`TILE_OPEN`) covers it, so a click anywhere on it opens it; its other
 * controls sit above that button.
 */
export const TILE =
  "group/tile relative flex min-w-0 flex-col rounded-card bg-surface inset-ring inset-ring-line-soft transition duration-150 ease-out hover:inset-ring-line has-[[data-tile-open]:focus-visible]:shadow-focus-field";

/** The button that opens a tile: its name, stretched over the whole tile. */
export const TILE_OPEN =
  "min-w-0 rounded-chip text-left outline-none after:absolute after:inset-0 after:rounded-card after:content-['']";

/** Where a tile's controls go: above its stretched button, so they take their own clicks. */
export const ABOVE = "relative z-10";

/**
 * The last tile: what adds one more, drawn as the outline of a tile still to come. It stays when
 * a search runs, unlike the tiles it follows.
 */
export function AddTile({
  label,
  name = label,
  hint,
  onClick,
}: {
  label: string;
  /** What a screen reader says: the label and more. */
  name?: string;
  hint: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={name}
      onClick={onClick}
      className="group/add flex min-h-16 items-center gap-3 rounded-card border border-dashed border-line-strong px-3 py-2.5 text-left outline-none transition-colors duration-150 ease-out hover:border-ink-3 hover:bg-hover focus-visible:shadow-focus-field"
    >
      <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-inset text-ink-3 transition-colors duration-150 group-hover/add:text-ink">
        <Plus aria-hidden width={16} height={16} />
      </span>
      <span className="flex min-w-0 flex-col">
        <span className="truncate text-body font-medium text-ink-2 group-hover/add:text-ink">{label}</span>
        <span className="truncate text-caption text-ink-3">{hint}</span>
      </span>
    </button>
  );
}

/** How a thing is doing, as a dot of its colour: what is wrong stands out, what is fine stays quiet. */
export type Health = "ok" | "busy" | "idle" | "warn" | "bad";

const DOTS: Record<Health, string> = {
  ok: "bg-green",
  busy: "bg-orange motion-safe:animate-pulse",
  idle: "inset-ring inset-ring-ink-3",
  warn: "bg-orange",
  bad: "bg-red",
};

const WORDS: Record<Health, string> = {
  ok: "text-ink-3",
  busy: "text-ink-2",
  idle: "text-ink-3",
  warn: "text-orange-ink",
  bad: "text-red-ink",
};

/** A dot and a few words on how a thing is doing. */
export function HealthLine({ health, children }: { health: Health; children: ReactNode }) {
  return (
    <span className={`flex min-w-0 items-center gap-1.5 text-caption ${WORDS[health]}`}>
      <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${DOTS[health]}`} />
      <span className="min-w-0 truncate">{children}</span>
    </span>
  );
}
