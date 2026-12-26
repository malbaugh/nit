import { onDom } from "~/shared/lib/event";
import { DisposableStore, type IDisposable } from "~/shared/lib/lifecycle";

/** The keys that walk the focus from one control to the next. Any other key is a shortcut or typing. */
const WALKS = /^(Tab|Arrow|Home$|End$|Page)/;

/**
 * Shows the focus ring (`focus-visible`, `styles/base.css`) only on what the keyboard brought the
 * focus to. A browser alone rings what you last clicked as soon as you press any key, and here
 * most keys are shortcuts; a closed dialog hands the focus back to what you clicked, too.
 */
export function followFocus(): IDisposable {
  const root = document.documentElement;
  const listening = new DisposableStore();
  const clicked = new WeakSet<EventTarget>();
  let by: "nothing" | "pointer" | "walk" | "shortcut" = "nothing";
  const onKey = (e: KeyboardEvent) => {
    by = WALKS.test(e.key) ? "walk" : "shortcut";
  };
  const onPointer = () => {
    by = "pointer";
    root.removeAttribute("data-keys");
  };
  const onFocus = ({ target }: FocusEvent) => {
    if (!target) return;
    if (by === "pointer") clicked.add(target);
    else if (by === "walk") clicked.delete(target);
    root.toggleAttribute("data-keys", (by === "walk" || by === "shortcut") && !clicked.has(target));
  };
  listening.add(onDom(window, "keydown", onKey, { capture: true }));
  listening.add(onDom(window, "pointerdown", onPointer, { capture: true }));
  listening.add(onDom(window, "focusin", onFocus, { capture: true }));
  return listening;
}

/**
 * Marks the page while the keyboard is what moves through it, until the pointer is used again:
 * what a key does then shows at once (`styles/motion.css`). A list walked with a held key would
 * trail behind it otherwise, and a panel opened by its key would keep you waiting.
 */
export function followHand(): IDisposable {
  const root = document.documentElement;
  const listening = new DisposableStore();
  const mark = (byKeys: boolean) => () => {
    if (root.hasAttribute("data-by-keys") !== byKeys) root.toggleAttribute("data-by-keys", byKeys);
  };
  listening.add(onDom(window, "keydown", mark(true), { capture: true }));
  for (const type of ["pointermove", "pointerdown"] as const)
    listening.add(onDom(window, type, mark(false), { capture: true, passive: true }));
  return listening;
}
