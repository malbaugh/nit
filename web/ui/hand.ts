import { onDom } from "../base/event";
import { DisposableStore, type IDisposable } from "../base/lifecycle";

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
