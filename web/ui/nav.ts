/**
 * The window of the Launchpad and Settings: a list of places on the window itself, and the page beside
 * it on a panel set into the window. In a narrow window the list is a bar across the top.
 */
export const WINDOW = "@container/frame size-full bg-canvas";
export const FRAME = "relative flex size-full flex-col @[720px]/frame:flex-row";
export const SIDEBAR =
  "flex shrink-0 items-center gap-1.5 px-2 py-2 @[720px]/frame:w-60 @[720px]/frame:flex-col @[720px]/frame:items-stretch @[720px]/frame:gap-0 @[720px]/frame:pt-2.5";
export const PANEL =
  "relative min-h-0 min-w-0 bg-page shadow-hairline-t @[720px]/frame:my-2 @[720px]/frame:mr-2 @[720px]/frame:rounded-window @[720px]/frame:shadow-raised";

/**
 * A place in that list: an icon, its name and what goes at its end. The icon is quieter than the
 * name until the row is the page shown or under the pointer.
 */
export const NAV_ITEM =
  "flex h-7 shrink-0 items-center gap-2 rounded-control px-2 text-left text-body text-ink-2 outline-none hover:bg-hover hover:text-ink focus-visible:shadow-focus-field aria-[current=page]:bg-selected aria-[current=page]:text-ink [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-ink-3 hover:[&_svg]:text-ink-2 aria-[current=page]:[&_svg]:text-ink";

/** The name over a group of them. */
export const NAV_LABEL = "flex h-7 shrink-0 items-center px-2 text-caption text-ink-3";
