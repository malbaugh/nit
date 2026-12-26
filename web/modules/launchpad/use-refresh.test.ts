import { expect, test } from "bun:test";
import { createActor, SimulatedClock, waitFor } from "xstate";
import { type ReadAll, refreshMachine } from "./use-refresh";

const refreshing = (readAll: ReadAll) => {
  const clock = new SimulatedClock();
  const actor = createActor(refreshMachine, { clock }).start();
  actor.send({ type: "REFRESH", of: 2, readAll });
  return { actor, clock };
};

test("a refresh says how far it is, then what came of it for a moment", async () => {
  const { actor, clock } = refreshing(async (onRead) => {
    onRead(1);
    return "2 changed";
  });
  expect(actor.getSnapshot().context).toMatchObject({ read: 1, of: 2, outcome: null });
  await waitFor(actor, (now) => now.matches("said"));
  expect(actor.getSnapshot().context.outcome).toBe("2 changed");
  clock.increment(4000);
  expect(actor.getSnapshot().value).toBe("idle");
});

test("Refresh pressed twice reads once, and one that breaks can be pressed again", async () => {
  let reads = 0;
  const readAll: ReadAll = async () => {
    reads++;
    throw new Error("offline");
  };
  const { actor } = refreshing(readAll);
  actor.send({ type: "REFRESH", of: 2, readAll });
  await waitFor(actor, (now) => now.matches("idle"));
  expect(reads).toBe(1);
  actor.send({ type: "REFRESH", of: 2, readAll });
  expect([actor.getSnapshot().value, reads]).toEqual(["refreshing", 2]);
  actor.stop();
});
