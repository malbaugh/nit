import { expect, test } from "bun:test";
import { createActor } from "xstate";
import { signInMachine } from "./SignIn";

test("a sign-in reruns the job only once it is seen to happen, so an expired login that reads as signed in never loops", () => {
  const see = (...seen: boolean[]) => {
    let reruns = 0;
    const actor = createActor(signInMachine.provide({ actions: { carryOn: () => void reruns++ } })).start();
    for (const isSignedIn of seen) actor.send({ type: "SEEN", isSignedIn });
    return [actor.getSnapshot().value, reruns];
  };
  expect(see()).toEqual(["reading", 0]);
  expect(see(false, false)).toEqual(["waiting", 0]);
  expect(see(false, true)).toEqual(["back", 1]);
  // Signed in when the dialog opens, and again when a failed rerun opens it afresh: you're asked.
  expect(see(true, true)).toEqual(["expired", 0]);
  // Signed out from there to sign in again: that one is seen to happen.
  expect(see(true, false, true)).toEqual(["back", 1]);
});
