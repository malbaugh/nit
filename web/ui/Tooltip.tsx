import { Tooltip as BaseTooltip } from "@base-ui/react/tooltip";
import { createContext, type ReactElement, type ReactNode, use } from "react";
import { keyLabel } from "./keys";

/**
 * Base UI tooltip with nit's look. The app-wide <Tooltip.Provider> sets the delay; once one
 * tooltip is open, its neighbours don't wait. It has no fade: the delay is wait enough.
 */
export function Tooltip({
  label,
  keys,
  side = "bottom",
  children,
}: {
  label: string;
  keys?: string;
  side?: "top" | "bottom" | "right";
  children: ReactElement<Record<string, unknown>>;
}) {
  // A button's key is an action's: after a rebind, the hint shows the key you chose.
  const shown = useBinding(keys);
  return (
    // Esc isn't a hint's to take: it goes on to what is open under it (a panel, the composer).
    <BaseTooltip.Root
      onOpenChange={(open, change) => {
        if (!open && change.reason === "escape-key") change.allowPropagation();
      }}
    >
      <BaseTooltip.Trigger render={children} />
      <BaseTooltip.Portal>
        <BaseTooltip.Positioner side={side} sideOffset={6} collisionPadding={8} className="z-50">
          {/* One line for a name; a sentence wraps at a readable width instead of crossing the window. */}
          <BaseTooltip.Popup className="flex min-h-6 max-w-[min(320px,calc(100vw-16px))] items-center gap-1.5 rounded-chip bg-tooltip px-2 py-1 text-caption font-medium text-pretty text-tooltip-fg shadow-pop">
            <span className="min-w-0">{label}</span>
            {shown ? <span className="shrink-0 self-start text-tooltip-fg/60">{keyLabel(shown)}</span> : null}
          </BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  );
}

export const TooltipProvider = ({ children }: { children: ReactNode }) => (
  <BaseTooltip.Provider delay={250} closeDelay={0} timeout={400}>
    {children}
  </BaseTooltip.Provider>
);

/**
 * A key, with an edge round it: a sequence ("g d") is a key for each step, with "then" between. `quiet` draws the
 * label alone, for a hint in a row. With `bound`, `k` is an action's default key and the key you
 * bound to it shows instead.
 */
export function Kbd({ k, quiet = false, bound = false }: { k: string; quiet?: boolean; bound?: boolean }) {
  const yours = useBinding(bound ? k : undefined);
  const shown = bound ? yours : k;
  if (!shown) return null;
  const label = keyLabel(shown);
  const cap = `inline-flex h-4.5 min-w-4.5 items-center justify-center rounded-chip px-1 font-sans text-micro font-medium ${
    quiet ? "text-ink-3" : "text-ink-2 shadow-key"
  }`;
  const steps = label.split(" ");
  if (quiet || steps.length === 1)
    return (
      <kbd data-key="" className={cap}>
        {label}
      </kbd>
    );
  // A sequence reads "g then d", so it never looks like two keys pressed together.
  return (
    <kbd data-key="" className="inline-flex items-center gap-1">
      {steps.map((step, i) => (
        <span key={`${i}:${step}`} className="contents">
          {i ? <span className="text-micro text-ink-3"> then </span> : null}
          <kbd data-key="" className={cap}>
            {step}
          </kbd>
        </span>
      ))}
    </kbd>
  );
}

/**
 * Which key a hint shows for an action's default key: yours if you bound another, none if you
 * unbound it. The keybinding service answers (shared/services/keybinding-service.tsx); a page without it,
 * or a test, shows keys as written.
 */
type BindingResolver = (k: string) => string | undefined;

/** The resolver, and the keys it answers for: new keys are a new value, so every hint draws again. */
const BindingContext = createContext<{ resolve: BindingResolver; keys: unknown }>({ resolve: (k) => k, keys: null });

export function BindingProvider({
  resolve,
  keys,
  children,
}: {
  resolve: BindingResolver;
  keys: unknown;
  children: ReactNode;
}) {
  return <BindingContext value={{ resolve, keys }}>{children}</BindingContext>;
}

/** The key a hint shows when it is written with an action's default key ("f", "Mod+\\"). */
export function useBinding(k: string | undefined): string | undefined {
  const { resolve } = use(BindingContext);
  return k ? resolve(k) : k;
}
