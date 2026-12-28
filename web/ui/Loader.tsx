import { type ReactNode, useEffect, useRef, useState } from "react";
import icon from "~/assets/icon.svg";
import { disposableInterval } from "~/shared/lib/async";
import { isMotionReduced } from "~/shared/lib/event";
import type { LoadStep } from "~/shared/lib/work";
import { Check } from "./icons";
import { Pixels, Shimmer } from "./marks";

const seconds = (ms: number) => `${(Math.max(0, ms) / 1000).toFixed(1)}s`;

/** Seconds since `from`, ticking: only this re-renders. */
function Elapsed({ from }: { from: number }) {
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    const ticking = disposableInterval(() => {
      if (document.visibilityState === "visible") setNow(performance.now());
    }, 250);
    return () => ticking.dispose();
  }, []);
  return <span className="loader-time">{seconds(now - from)}</span>;
}

/** How long a loader waits before it shows, so work that is quickly done never flashes it. */
const SHOWS_AFTER_MS = 150;
const LEAVES_IN_MS = 160;

/**
 * nit's mark over what it is doing, one step at a time: a step under way shimmers with its time
 * running, and one that is done keeps what came of it. New steps come under the ones there, so
 * nothing moves. index.html draws the same thing before the script runs (`.loader`, overlays.css).
 */
export function Loader({
  steps,
  since,
  isDone = false,
  onGone,
  children,
}: {
  steps: LoadStep[];
  /** When the wait began, on `performance.now()`'s clock; null when the loader was on screen already. */
  since: number | null;
  /** What was waited for is drawn behind it: the loader fades from over it, then `onGone`. */
  isDone?: boolean;
  onGone?: () => void;
  /** Under the steps: a way out. */
  children?: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [first] = useState(() => ({
    // Drawn before by index.html, so they don't arrive again.
    steps: steps.length,
    delay: since === null ? null : SHOWS_AFTER_MS - (performance.now() - since),
  }));
  useEffect(() => {
    if (!isDone) return;
    const opacity = Number(getComputedStyle(box.current as Element).opacity);
    const isStill = isMotionReduced();
    // Never shown: there is nothing to fade.
    if (!opacity || isStill) return onGone?.();
    const leaving = (box.current as Element).animate([{ opacity }, { opacity: 0 }], {
      duration: LEAVES_IN_MS,
      easing: "ease-out",
      fill: "forwards",
    });
    leaving.onfinish = () => onGone?.();
    return () => leaving.cancel();
  }, [isDone, onGone]);
  return (
    <div
      ref={box}
      className={`loader ${isDone ? "pointer-events-none" : ""}`}
      data-shown={first.delay === null || undefined}
      style={first.delay === null ? undefined : { animationDelay: `${first.delay}ms` }}
    >
      <img className="loader-logo" src={icon} alt="" width={40} height={40} />
      <ol className="loader-steps" aria-live="polite">
        {steps.map((step, i) => (
          <li key={step.label} data-still={i < first.steps || undefined}>
            {step.done ? <Check className="loader-mark" /> : <Pixels />}
            <span className="loader-label">{step.done ? step.label : <Shimmer>{step.label}</Shimmer>}</span>
            {step.done ? (
              <>
                {step.detail ? <span className="loader-detail">{step.detail}</span> : null}
                <span className="loader-time">{seconds(step.ms ?? 0)}</span>
              </>
            ) : (
              <Elapsed from={step.startedAt} />
            )}
          </li>
        ))}
      </ol>
      {children}
    </div>
  );
}
