import type { HTMLAttributes, ReactNode } from "react";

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
