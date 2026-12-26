import type { ReactNode } from "react";
import { Button } from "./Button";

/**
 * A whole pane with nothing to show, or nothing it could: an icon, what is so, why, and the way on.
 * Every such screen is this one. It hangs from a fixed height, so what opens under it moves nothing.
 */
export function EmptyState({
  icon,
  title,
  body,
  actions,
  facts,
  children,
}: {
  /** From `ui/icons.ts`: these screens draw nothing of their own. */
  icon: ReactNode;
  title: string;
  body?: string;
  /** The way on from here: a screen that says only what is wrong leaves the reader stuck. */
  actions?: ReactNode;
  /** What changed, a short line each, where that is the news. */
  facts?: ReactNode;
  /** What there is to look into, under everything else. */
  children?: ReactNode;
}) {
  return (
    <div className="@container-size h-full min-h-0 flex-1 scrolls bg-page">
      <div className="mx-auto flex w-full max-w-md flex-col items-center px-6 pt-[max(2rem,calc(42cqh-6rem))] pb-10 text-center">
        <span className="text-ink-3 [&>svg]:size-7">{icon}</span>
        <h2 className="mt-3 text-title font-medium text-balance wrap-break-word text-ink">{title}</h2>
        {body ? <p className="mt-1 max-w-sm text-body text-balance wrap-break-word text-ink-3">{body}</p> : null}
        {facts ? <div className="mt-4 flex max-w-full flex-col items-center gap-1.5">{facts}</div> : null}
        {actions ? <div className="mt-5 flex flex-wrap items-center justify-center gap-2">{actions}</div> : null}
        {children ? <div className="mt-8 w-full text-left">{children}</div> : null}
      </div>
    </div>
  );
}

/** A list with no rows: what it has none of, and what to try. */
export const EmptyList = ({ title, children }: { title: string; children?: ReactNode }) => (
  <div className="flex flex-col items-center gap-0.5 px-6 py-10 text-center">
    <p className="text-body text-ink-2">{title}</p>
    {children ? <p className="text-caption text-ink-3">{children}</p> : null}
  </div>
);

/** Nothing to show in a list or a panel: one quiet line where the rows would be. */
export const EmptyLine = ({ children, className = "" }: { children: ReactNode; className?: string }) => (
  <p className={`px-2 py-2 text-caption text-ink-3 ${className}`}>{children}</p>
);

/** Every review nit has, from a screen that has none to show. */
export function AllReviews({ tone = "secondary" }: { tone?: "primary" | "secondary" | "ghost" }) {
  return (
    <Button tone={tone} onClick={() => window.location.assign("/")}>
      All reviews
    </Button>
  );
}

/** Loads this tab again: nit may be back, or the change made. */
export function Reload({ tone = "primary" }: { tone?: "primary" | "secondary" }) {
  return (
    <Button tone={tone} onClick={() => window.location.reload()}>
      Reload
    </Button>
  );
}

/**
 * One thing nit needs from you, why, the one action that gives it, and a
 * way to put it off. Everything else waits behind it.
 */
export function OneAsk({
  title,
  children,
  action,
  onLater,
  bare = false,
}: {
  title: ReactNode;
  /** Why it's needed: a sentence. */
  children: ReactNode;
  /** The one action, a primary button. */
  action: ReactNode;
  /** "Not now": left out when the ask can't be put off. */
  onLater?: () => void;
  /** Inside another card: no card of its own. */
  bare?: boolean;
}) {
  return (
    <section className={bare ? "" : "rounded-card bg-inset px-3.5 py-3"}>
      <h3 className="text-body font-medium text-ink">{title}</h3>
      <p className="mt-1 text-caption text-pretty text-ink-2">{children}</p>
      <div className="mt-3 flex items-center gap-1.5">
        {action}
        {onLater ? (
          <Button tone="ghost" size="sm" onClick={onLater}>
            Not now
          </Button>
        ) : null}
      </div>
    </section>
  );
}
