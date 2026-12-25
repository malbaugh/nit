/** One thing in the status bar: as tall as the bar, so its hover fills it edge to edge. */
export const statusItem = (tone = "text-ink-2 hover:text-ink") =>
  `flex h-6 min-w-0 shrink-0 items-center gap-1.5 px-2 text-caption tabular-nums outline-none hover:bg-hover focus-visible:bg-hover data-popup-open:bg-selected ${tone}`;
