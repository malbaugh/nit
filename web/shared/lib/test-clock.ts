import { afterEach, beforeEach, jest } from "bun:test";

/** How far the clock moves before what came due may settle; finer than any pause a service keeps. */
const STEP_MS = 10;

/** Puts the file's tests on a clock they move with `wait`, so a pause or a retry costs no real time. */
export function onTestClock() {
  beforeEach(() => jest.useFakeTimers());
  afterEach(() => jest.useRealTimers());
}

/**
 * Moves the test's clock on by `ms`, a step at a time, letting what each step started settle before
 * the next, as the same time passing would.
 */
export async function wait(ms = 0) {
  let left = ms;
  do {
    const step = Math.min(STEP_MS, left);
    jest.advanceTimersByTime(step);
    left -= step;
    await new Promise((resolve) => setImmediate(resolve));
  } while (left > 0);
}
