import { afterEach, expect, test } from "bun:test";
import { onceShown } from "./event";

const real = globalThis.document;
afterEach(() => {
  globalThis.document = real;
});

/** A page the browser draws ahead of a click, and the click. */
function drawnAhead() {
  const page = Object.assign(new EventTarget(), { prerendering: true });
  globalThis.document = page as unknown as Document;
  return () => {
    page.prerendering = false;
    page.dispatchEvent(new Event("prerenderingchange"));
  };
}

test("what waits for you to see the page runs at once in a page you opened", () => {
  let runs = 0;
  onceShown(() => runs++);
  expect(runs).toBe(1);
});

test("in a page drawn ahead of a click it runs when the click comes, once", () => {
  const click = drawnAhead();
  let runs = 0;
  onceShown(() => runs++);
  expect(runs).toBe(0);
  click();
  click();
  expect(runs).toBe(1);
});

test("one let go of before the click never runs", () => {
  const click = drawnAhead();
  let runs = 0;
  onceShown(() => runs++).dispose();
  click();
  expect(runs).toBe(0);
});
