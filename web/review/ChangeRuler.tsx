import type { DiffLineAnnotation, FileDiffMetadata } from "@pierre/diffs";
import type { CodeViewHandle } from "@pierre/diffs/react";
import { type RefObject, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { onDom } from "../base/event";
import { changeRuns } from "../platform/lines";
import type { Side } from "../platform/types";

type Mark = { side: Side | "note"; top: number; height: number };
type Note = Pick<DiffLineAnnotation<unknown>, "side" | "lineNumber">;

/** A one-line change in a long file is still something to see. */
const LEAST = 3;

/**
 * The whole file beside its code, in place of a scrollbar: what was removed on the left of it and
 * added on the right, a dot at each comment, and the part on screen lit. Each mark is where the
 * code really is, folds and comments counted. Press anywhere to go there, or drag.
 */
export function ChangeRuler<T>({
  view,
  scroller,
  file,
  notes,
}: {
  view: RefObject<CodeViewHandle<T, undefined> | null>;
  scroller: HTMLElement | null;
  file: FileDiffMetadata;
  notes: readonly Note[];
}) {
  const ruler = useRef<HTMLDivElement>(null);
  const lit = useRef<HTMLDivElement>(null);
  const [marks, setMarks] = useState<Mark[]>([]);

  useEffect(() => {
    if (!scroller) return;
    const showOnScreen = () => {
      const { scrollTop, clientHeight, scrollHeight } = scroller;
      if (!lit.current) return;
      lit.current.style.height = `${(clientHeight / scrollHeight) * 100}%`;
      lit.current.style.top = `${(scrollTop / scrollHeight) * 100}%`;
      lit.current.hidden = clientHeight >= scrollHeight;
    };
    const measure = () => {
      showOnScreen();
      const code = view.current?.getInstance();
      const drawn = code?.getRenderedItems().find((item) => item.id === file.name);
      const from = code?.getTopForItem(file.name);
      if (drawn?.type !== "diff" || from === undefined) return null;
      const place = (side: Side, start: number, end: number) => {
        const [a, b] = [drawn.instance.getLinePosition(start, side), drawn.instance.getLinePosition(end, side)];
        return a && b
          ? { top: (from + a.top) / scroller.scrollHeight, height: (b.top + b.height - a.top) / scroller.scrollHeight }
          : null;
      };
      const next: Mark[] = [];
      for (const { side, start, end } of changeRuns(file)) {
        const at = place(side, start, end);
        if (at) next.push({ side, ...at });
      }
      for (const { side, lineNumber } of notes) {
        const at = lineNumber ? place(side, lineNumber, lineNumber) : { top: 0, height: 0 };
        if (at) next.push({ side: "note", ...at });
      }
      return next;
    };
    const scrolling = onDom(scroller, "scroll", showOnScreen, { passive: true });
    // Heard once as it starts watching, then as unfolding, a comment opening or a narrower pane moves
    // the lines. Drawn in this frame, not the next: the marks would be seen beside the lines' old places.
    const resized = new ResizeObserver(() => {
      const next = measure();
      if (next) flushSync(() => setMarks(next));
    });
    resized.observe(scroller);
    // The lines' own box too: the code's height follows it, a frame after for anyone watching only that.
    for (const el of scroller.querySelectorAll(":scope > *, :scope > * > *")) resized.observe(el);
    return () => {
      scrolling.dispose();
      resized.disconnect();
    };
  }, [view, scroller, file, notes]);

  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !scroller || !ruler.current || !lit.current) return;
    e.preventDefault();
    const el = ruler.current;
    const box = el.getBoundingClientRect();
    const on = lit.current.getBoundingClientRect();
    // Taken by what is lit, it moves from where it is; pressed elsewhere, that place comes to the middle.
    const held = e.clientY >= on.top && e.clientY <= on.bottom ? e.clientY - on.top : on.height / 2;
    const go = (y: number) => {
      scroller.scrollTo({ top: ((y - held - box.top) / box.height) * scroller.scrollHeight });
    };
    go(e.clientY);
    el.setPointerCapture(e.pointerId);
    const moving = onDom(el, "pointermove", (m) => go(m.clientY));
    onDom(el, "lostpointercapture", () => moving.dispose(), { once: true });
  };
  return (
    <div
      ref={ruler}
      aria-hidden
      data-ruler=""
      onPointerDown={drag}
      onWheel={(e) => scroller?.scrollBy({ top: e.deltaY })}
      className="group/ruler absolute inset-y-0 right-0 z-20 w-3.5 touch-none bg-page shadow-hairline-l select-none"
    >
      <div
        ref={lit}
        className="absolute inset-x-0 min-h-6 bg-ink/14 group-hover/ruler:bg-ink/20 group-active/ruler:bg-ink/28"
      />
      {marks.map((m, i) => (
        <span
          // biome-ignore lint/suspicious/noArrayIndexKey: marks are only drawn, top to bottom
          key={i}
          className={`pointer-events-none absolute ${
            m.side === "note"
              ? "left-1 size-1.5 rounded-full bg-accent-ink ring-2 ring-page"
              : m.side === "additions"
                ? "right-0.5 w-1 bg-green"
                : "left-0.5 w-1 bg-red"
          }`}
          style={
            m.side === "note"
              ? { top: `min(${m.top * 100}%, 100% - 6px)` }
              : { top: `${m.top * 100}%`, height: `max(${m.height * 100}%, ${LEAST}px)` }
          }
        />
      ))}
    </div>
  );
}
