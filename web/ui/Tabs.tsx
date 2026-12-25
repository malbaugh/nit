import { Tabs as Base } from "@base-ui/react/tabs";
import type { ReactNode } from "react";
import { IconContext } from "./icons";
import { Tooltip } from "./Tooltip";

/**
 * The places of a window, in its title bar: cells as tall as the bar, a hairline at each side of
 * the one you are at, and no line under it, so it opens onto the page below. Nothing slides: a
 * place is gone to many times an hour, mostly by its key.
 * Where the bar is narrow the names go and the icons stay, with a tooltip. Arrow keys move
 * between them. For what one pane shows use PaneHeader; for a filter of one list, TextSegmented.
 */
export function Tabs<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  /** `total`: how many things the place holds. */
  options: { value: T; label: string; icon: ReactNode; total?: number }[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <Base.Root value={value} onValueChange={(v) => onChange(v as T)} className="shrink-0">
      <Base.List aria-label={label} className="flex items-center">
        {options.map((o) => (
          <Base.Tab
            key={o.value}
            value={o.value}
            title={o.label}
            className="group/tab relative flex h-10 not-first:-ml-px items-center border-x border-transparent px-3 text-body data-active:border-line data-active:bg-page data-active:after:absolute data-active:after:inset-x-0 data-active:after:-bottom-px data-active:after:h-px data-active:after:bg-page"
          >
            <span className="flex items-center gap-1.5 text-ink-2 group-hover/tab:text-ink group-data-active/tab:text-ink">
              <IconContext.Provider value={{ size: 14 }}>{o.icon}</IconContext.Provider>
              <span className="@max-3xl/title:sr-only">{o.label}</span>
              {o.total ? (
                <span className="text-caption font-normal text-ink-3 tabular-nums">{o.total.toLocaleString("en")}</span>
              ) : null}
            </span>
          </Base.Tab>
        ))}
      </Base.List>
    </Base.Root>
  );
}

/**
 * The head of a side pane: the name of what it shows, and at the end an icon for each thing it
 * can show. The icons never move, whichever is open, so a pane is switched without looking.
 */
export function PaneHeader<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  /** `count`: how many there are, beside the name when it is open and the icon when it isn't. */
  options: { value: T; label: string; icon: ReactNode; count?: number; keys?: string }[];
  onChange: (v: T) => void;
  label: string;
}) {
  const open = options.find((o) => o.value === value) ?? options[0];
  return (
    <div className="relative z-10 flex h-9 shrink-0 items-center gap-1.5 pr-1.5 pl-3 shadow-hairline-b">
      <h2 className="truncate text-body font-medium text-ink">{open.label}</h2>
      {open.count ? (
        <span className="text-caption text-ink-3 tabular-nums">{open.count.toLocaleString("en")}</span>
      ) : null}
      <Base.Root value={value} onValueChange={(v) => onChange(v as T)} className="ml-auto shrink-0">
        <Base.List aria-label={label} className="flex items-center gap-0.5">
          {options.map((o) => (
            <Tooltip key={o.value} label={o.label} keys={o.keys}>
              <Base.Tab
                value={o.value}
                aria-label={o.count ? `${o.label} ${o.count}` : o.label}
                className="flex h-6 min-w-7 items-center justify-center gap-1 rounded-control px-1.5 text-ink-3 hover:text-ink data-active:text-accent-ink"
              >
                <IconContext.Provider value={{ size: 16 }}>{o.icon}</IconContext.Provider>
                {o.count && o.value !== value ? (
                  <span className="text-micro font-medium tabular-nums">{o.count.toLocaleString("en")}</span>
                ) : null}
              </Base.Tab>
            </Tooltip>
          ))}
        </Base.List>
      </Base.Root>
    </div>
  );
}
