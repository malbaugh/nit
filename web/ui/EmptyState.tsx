import type { ReactNode } from "react";
import { Button } from "./Button";

/** Nothing to show in a whole pane: what is so, why, and the way on, read from one left edge. */
export function EmptyState({
  icon,
  title,
  body,
  actions,
  children,
}: {
  icon: ReactNode;
  title: string;
  body: string;
  /** The way on from here: a screen that says only what is wrong leaves the reader stuck. */
  actions?: ReactNode;
  /** What nit does about it by itself. */
  children?: ReactNode;
}) {
  return (
    <div className="flex h-full justify-center overflow-y-auto overscroll-y-none bg-page px-6">
      <div className="my-auto grid w-full max-w-sm grid-cols-[auto_minmax(0,1fr)] gap-x-3 pb-[12vh]">
        <span className="flex h-5.5 items-center text-ink-3">{icon}</span>
        <div className="min-w-0">
          <p className="text-title font-semibold text-ink">{title}</p>
          <p className="mt-0.5 text-body text-pretty wrap-break-word text-ink-3">{body}</p>
          {actions ? <div className="mt-4 flex flex-wrap items-center gap-2">{actions}</div> : null}
          {children ? <div className="mt-4">{children}</div> : null}
        </div>
      </div>
    </div>
  );
}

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
