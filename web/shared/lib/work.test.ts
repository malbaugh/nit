import { expect, test } from "bun:test";
import { createActor, SimulatedClock, waitFor } from "xstate";
import { noop } from "./lifecycle";
import { confirmMachine, stepped, workMachine } from "./work";

/** Work that ends when told to. */
function held() {
  let end = noop;
  let fail = (_: Error) => {};
  let started = 0;
  const work = () => {
    started++;
    return new Promise<void>((done, failed) => {
      end = done;
      fail = failed;
    });
  };
  return { work, end: () => end(), fail: (e: Error) => fail(e), started: () => started };
}

const begin = (isDoneBrief = false) => {
  const clock = new SimulatedClock();
  return { clock, actor: createActor(workMachine, { clock, input: { isDoneBrief } }).start() };
};

test("a second press while it works does nothing", async () => {
  const { actor } = begin();
  const job = held();
  actor.send({ type: "START", work: job.work });
  actor.send({ type: "START", work: job.work });
  expect(job.started()).toBe(1);
  job.end();
  await waitFor(actor, (s) => s.matches("done"));
  actor.send({ type: "START", work: job.work });
  expect(job.started()).toBe(2);
});

test("only work that takes a while shows as slow", () => {
  const { actor, clock } = begin();
  actor.send({ type: "START", work: held().work });
  clock.increment(149);
  expect(actor.getSnapshot().matches({ working: "slow" })).toBe(false);
  clock.increment(1);
  expect(actor.getSnapshot().matches({ working: "slow" })).toBe(true);
});

test("a failure stands until it is cleared or tried again", async () => {
  const { actor, clock } = begin(true);
  const job = held();
  actor.send({ type: "START", work: job.work, of: "main" });
  job.fail(new Error("no"));
  const failed = await waitFor(actor, (s) => s.matches("failed"));
  expect([failed.context.of, (failed.context.error as Error).message]).toEqual(["main", "no"]);
  clock.increment(60_000);
  expect(actor.getSnapshot().matches("failed")).toBe(true);
  actor.send({ type: "CLEAR" });
  expect(actor.getSnapshot().matches("idle")).toBe(true);
});

test("each failure is counted, and a success doesn't reset the count", async () => {
  const { actor } = begin();
  for (const outcome of ["fail", "fail", "end"] as const) {
    const job = held();
    actor.send({ type: "START", work: job.work });
    if (outcome === "fail") job.fail(new Error("no"));
    else job.end();
    await waitFor(actor, (s) => !s.matches("working"));
  }
  expect([actor.getSnapshot().value, actor.getSnapshot().context.failures]).toEqual(["done", 2]);
});

test("done is taken back after a while only where that was asked for", async () => {
  for (const [isDoneBrief, after] of [
    [true, "idle"],
    [false, "done"],
  ] as const) {
    const { actor, clock } = begin(isDoneBrief);
    actor.send({ type: "START", work: async () => {} });
    await waitFor(actor, (s) => s.matches("done"));
    clock.increment(4000);
    expect(actor.getSnapshot().matches(after)).toBe(true);
  }
});

test("a second press does it; leaving, or waiting where the question is brief, takes it back", () => {
  const ask = (isBrief: boolean) => {
    const clock = new SimulatedClock();
    const actor = createActor(confirmMachine, { clock, input: { isBrief } }).start();
    actor.send({ type: "PRESS" });
    return { clock, actor, at: () => actor.getSnapshot().value };
  };
  const pressed = ask(false);
  expect(pressed.at()).toBe("asking");
  pressed.actor.send({ type: "PRESS" });
  pressed.actor.send({ type: "LEAVE" });
  expect(pressed.at()).toBe("doing");
  const left = ask(false);
  left.clock.increment(3000);
  expect(left.at()).toBe("asking");
  left.actor.send({ type: "LEAVE" });
  expect(left.at()).toBe("resting");
  const brief = ask(true);
  brief.clock.increment(3000);
  expect(brief.at()).toBe("resting");
});

test("steps that overlap each end on their own", () => {
  let steps = stepped([], { start: "Finding pull request #7" }, 10);
  steps = stepped(steps, { start: "Fetching its commits" }, 20);
  steps = stepped(steps, { done: "Finding pull request #7", detail: "feat → main", ms: 5 }, 30);
  expect(steps).toEqual([
    { label: "Finding pull request #7", startedAt: 10, done: true, detail: "feat → main", ms: 5 },
    { label: "Fetching its commits", startedAt: 20, done: false },
  ]);
});
