import { expect, test } from "bun:test";
import { disposableTimeout, RunOnceScheduler, retryEachFrame, whenPainted } from "./async";
import { Emitter, onDom } from "./event";
import { DisposableStore, MutableDisposable, toDisposable } from "./lifecycle";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

test("a store disposes what it holds once, newest first, and at once after it is disposed", () => {
  const order: string[] = [];
  const store = new DisposableStore();
  store.add(toDisposable(() => order.push("first")));
  store.add(toDisposable(() => order.push("second")));
  store.dispose();
  store.dispose();
  expect(order).toEqual(["second", "first"]);
  store.add(toDisposable(() => order.push("late")));
  expect(order).toEqual(["second", "first", "late"]);
});

test("a mutable disposable holds one thing: the next disposes the last", () => {
  const disposed: number[] = [];
  const slot = new MutableDisposable();
  slot.value = toDisposable(() => disposed.push(1));
  slot.value = toDisposable(() => disposed.push(2));
  expect(disposed).toEqual([1]);
  slot.dispose();
  slot.value = toDisposable(() => disposed.push(3));
  expect(disposed).toEqual([1, 2, 3]);
});

test("an emitter tells listeners in order, and one that leaves mid-fire is not told after", () => {
  const emitter = new Emitter<number>();
  const heard: string[] = [];
  const second = { dispose() {} };
  emitter.event((n) => {
    heard.push(`a${n}`);
    second.dispose();
  });
  Object.assign(
    second,
    emitter.event((n) => heard.push(`b${n}`)),
  );
  emitter.fire(1);
  expect(heard).toEqual(["a1"]);
  expect(emitter.hasListeners).toBe(true);
});

test("a timeout disposed first never runs; a scheduler asked twice runs once", async () => {
  let ran = 0;
  disposableTimeout(() => ran++, 5).dispose();
  const scheduler = new RunOnceScheduler(() => ran++, 10);
  scheduler.schedule();
  scheduler.schedule();
  expect(scheduler.isScheduled).toBe(true);
  await wait(30);
  expect(ran).toBe(1);
  expect(scheduler.isScheduled).toBe(false);
  scheduler.schedule();
  scheduler.dispose();
  await wait(30);
  expect(ran).toBe(1);
});

test("a DOM listener is removed with its disposable", () => {
  const target = new EventTarget();
  let heard = 0;
  const listener = onDom(target, "ping", () => heard++);
  target.dispatchEvent(new Event("ping"));
  listener.dispose();
  target.dispatchEvent(new Event("ping"));
  expect(heard).toBe(1);
});

test("a retry each frame stops once it succeeds, or after its frames, or when disposed", async () => {
  Object.assign(globalThis, {
    requestAnimationFrame: (run: () => void) => setTimeout(run, 0),
    cancelAnimationFrame: (handle: number) => clearTimeout(handle),
  });
  let tries = 0;
  retryEachFrame(() => ++tries === 3, 10);
  await wait(30);
  expect(tries).toBe(3);
  let failing = 0;
  retryEachFrame(() => {
    failing++;
    return false;
  }, 4);
  await wait(30);
  expect(failing).toBe(5); // now, and four frames after
  let stopped = 0;
  retryEachFrame(() => {
    stopped++;
    return false;
  }, 10).dispose();
  await wait(30);
  expect(stopped).toBe(1);
});

test("waiting for a paint gives up after a moment where no frame comes (a hidden tab)", async () => {
  const startedAt = performance.now();
  await whenPainted(20);
  expect(performance.now() - startedAt).toBeLessThan(200);
});
