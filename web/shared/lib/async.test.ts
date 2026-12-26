import { expect, test } from "bun:test";
import { settledWithin } from "./async";
import { noop } from "./lifecycle";

const after = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

test("waiting for work ends when all of it is done, one that failed included", async () => {
  let isDone = false;
  const slow = after(20).then(() => {
    isDone = true;
  });
  await settledWithin([slow, Promise.reject(new Error("no answer"))], 5_000);
  expect(isDone).toBe(true);
});

test("work that never ends is waited for no longer than it's given", async () => {
  const startedAt = performance.now();
  await settledWithin([new Promise(noop)], 20);
  expect(performance.now() - startedAt).toBeLessThan(1_000);
});
