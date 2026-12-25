import type { ReactNode } from "react";
import { Button } from "./Button";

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
