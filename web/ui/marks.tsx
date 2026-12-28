import { Children, type HTMLAttributes, type ReactNode, useEffect, useState } from "react";
import { disposableInterval, disposableTimeout } from "~/shared/lib/async";
import { NavArrowRight } from "./icons";

/** Work under way, where there is room for 12px. */
export const Spinner = ({ className = "" }: { className?: string }) => (
  <span
    aria-hidden
    className={`inline-block size-3 shrink-0 animate-spin rounded-full border-2 border-line-strong border-t-ink-2 ${className}`}
  />
);

/** A line of text that has not arrived yet. */
export const Skeleton = ({ className = "" }: { className?: string }) => (
  <span aria-hidden className={`block h-2 animate-pulse rounded-full bg-selected ${className}`} />
);

/** The pixel grid drawn beside work under way (`.pixels`, overlays.css). */
export const Pixels = () => (
  <span className="pixels" aria-hidden="true">
    {Array.from({ length: 9 }, (_, i) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: nine fixed cells
      <i key={i} />
    ))}
  </span>
);

/**
 * Words for work under way, with a light passing over them (`.shimmer`, overlays.css). The light is
 * the same words again, drawn brighter by the style alone, so they are read and found once.
 */
export const Shimmer = ({ children, className = "" }: { children: ReactNode; className?: string }) => (
  <span className={`shimmer inline-block ${className}`}>
    {children}
    <span aria-hidden data-words={Children.toArray(children).join("")} />
  </span>
);

/** A wait told in words, such as "Reading the notes": the pixel loader, then the words shimmering. */
export const Waiting = ({ children, className = "" }: { children: ReactNode; className?: string }) => (
  <output className={`flex items-center gap-2 ${className}`}>
    <Pixels />
    <Shimmer>{children}</Shimmer>
  </output>
);

/** "0:42", "12:05": how long since `since` (ms), ticking each second. */
export function Elapsed({ since, className = "" }: { since: number; className?: string }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const ticking = disposableInterval(() => {
      if (document.visibilityState === "visible") setNow(Date.now());
    }, 1000);
    return () => ticking.dispose();
  }, []);
  const s = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <span className={`font-mono tabular-nums ${className}`}>
      {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
    </span>
  );
}

/** Whether the time `ms` has come, turning true when it does: work quicker than a moment shows nothing. */
export function useAfter(ms: number) {
  const [, wake] = useState(0);
  useEffect(() => {
    const wait = ms - Date.now();
    if (wait <= 0) return;
    const timer = disposableTimeout(() => wake((n) => n + 1), wait);
    return () => timer.dispose();
  }, [ms]);
  return Date.now() >= ms;
}

/** A small ring that fills as files are marked viewed. */
export function ProgressRing({ value, size = 14 }: { value: number; size?: number }) {
  const r = (size - 2.5) / 2;
  const c = 2 * Math.PI * r;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="-rotate-90" aria-hidden="true">
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--line-strong)" strokeWidth="2" />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke={value >= 1 ? "var(--green)" : "var(--accent)"}
        strokeWidth="2"
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - Math.min(1, value))}
        className="transition-[stroke-dashoffset] duration-240 ease-in-out"
      />
    </svg>
  );
}

/** One meaning each: accent is yours or selected, green added or done, orange a draft or changed, red removed or failed. */
const TONES = {
  neutral: "text-ink-2 inset-ring-line-strong",
  accent: "text-accent-ink inset-ring-accent/45",
  green: "text-green-ink inset-ring-green/45",
  orange: "text-orange-ink inset-ring-orange/45",
  red: "text-red-ink inset-ring-red/45",
};
export type ChipTone = keyof typeof TONES;

/** A small label or count: an outline and no fill, 18px high, the micro size. `mono` for figures that line up. */
export function Chip({
  tone = "neutral",
  mono = false,
  className = "",
  children,
  ...props
}: HTMLAttributes<HTMLSpanElement> & { tone?: ChipTone; mono?: boolean; children: ReactNode }) {
  return (
    <span
      className={`inline-flex h-4.5 shrink-0 items-center gap-1 rounded-chip px-1.5 inset-ring text-micro font-medium whitespace-nowrap ${
        mono ? "font-mono tabular-nums" : ""
      } ${TONES[tone]} ${className}`}
      {...props}
    >
      {children}
    </span>
  );
}

/** The arrow of something that opens in place: it points right, and turns down once open. */
export const Disclosure = ({ open, className = "" }: { open: boolean; className?: string }) => (
  <NavArrowRight
    width={12}
    height={12}
    data-open={open || undefined}
    className={`shrink-0 transition-transform duration-150 ease-in-out data-open:rotate-90 ${className}`}
  />
);

/** One thing in the status bar: as tall as the bar, so its hover fills it edge to edge. */
export const statusItem = (tone = "text-ink-2 hover:text-ink") =>
  `flex h-6 min-w-0 shrink-0 items-center gap-1.5 px-2 text-caption tabular-nums outline-none hover:bg-hover focus-visible:bg-hover data-popup-open:bg-selected ${tone}`;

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

/**
 * `value`, or while it is null the last one that wasn't, for at most `ms`: what is on screen stays
 * through a short wait, and a long one is said. The caller tells the two apart by identity.
 */
export function useHeld<T>(value: T | null, ms: number): T | null {
  const [last, setLast] = useState(() => value);
  if (value !== null && value !== last) setLast(() => value);
  const [waited, setWaited] = useState(false);
  const isWaiting = value === null;
  useEffect(() => {
    if (!isWaiting) return;
    const wait = disposableTimeout(() => setWaited(true), ms);
    return () => {
      wait.dispose();
      setWaited(false);
    };
  }, [isWaiting, ms]);
  return value ?? (waited ? null : last);
}
