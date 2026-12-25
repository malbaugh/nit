import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { onDom } from "../base/event";

/** Where a page's bar sits once you've scrolled into the page. */
const REACHED = 48;

/** What you do to scroll by hand: from then on the list follows the scroll. */
const BY_HAND = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

const pagesIn = (scroller: HTMLElement) => [...scroller.querySelectorAll<HTMLElement>("[data-settings-page]")];

/**
 * Settings is one long page: `wanted` scrolls to its part, and the part you've scrolled to is `shown`.
 * Until you scroll by hand, the part asked for stays at the top while the answers above it come in
 * and change their height. `scroller` is null until it is on the page, and while a search has it.
 */
export function usePageScroll(scroller: HTMLElement | null, wanted: string) {
  const [shown, setShown] = useState(wanted);
  // A new object each time, so asking for the part you left again scrolls back to it.
  const [asked, setAsked] = useState({ page: wanted });
  const held = useRef(true);

  useLayoutEffect(() => {
    const target = scroller?.querySelector<HTMLElement>(`[data-settings-page="${asked.page}"]`);
    if (!scroller || !target) return;
    held.current = true;
    const jump = () => {
      if (held.current) scroller.scrollTo({ top: target.offsetTop });
    };
    jump();
    const resized = new ResizeObserver(jump);
    for (const page of pagesIn(scroller)) resized.observe(page);
    return () => resized.disconnect();
  }, [scroller, asked]);

  useEffect(() => {
    if (!scroller) return;
    const release = () => {
      held.current = false;
    };
    const follow = () => {
      if (held.current) return;
      const pages = pagesIn(scroller);
      // At the end the last part is the one on screen, though it may be too short to reach the top.
      const isAtEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 1;
      const at = isAtEnd ? pages.at(-1) : pages.findLast((p) => p.offsetTop <= scroller.scrollTop + REACHED);
      if (at?.dataset.settingsPage) setShown(at.dataset.settingsPage);
    };
    const listening = BY_HAND.map((type) => onDom(scroller, type, release, { passive: true }));
    listening.push(onDom(scroller, "scroll", follow, { passive: true }));
    return () => {
      for (const l of listening) l.dispose();
    };
  }, [scroller]);

  const show = (page: string) => {
    setShown(page);
    setAsked({ page });
  };
  // Back, Forward and a link into Settings ask through the address.
  const [address, setAddress] = useState(wanted);
  if (address !== wanted) {
    setAddress(wanted);
    if (wanted !== asked.page) show(wanted);
  }
  return { shown, show };
}
