import { expect, test } from "bun:test";
import { createActor, waitFor } from "xstate";
import { noop } from "~/shared/lib/lifecycle";
import { linkTitle, type OpenReview, openReviewMachine } from "./open-review";

/** Opens a review whose answer the test gives, and notes where the page goes. */
function opening(review: Partial<OpenReview> = {}) {
  const went: string[] = [];
  const answer = Promise.withResolvers<{ id: string; at?: string }>();
  let say: Parameters<OpenReview["ask"]>[0] = noop;
  const actor = createActor(openReviewMachine, { input: { go: (path) => void went.push(path) } }).start();
  const ask: OpenReview["ask"] = (onStep) => {
    say = onStep;
    return answer.promise;
  };
  actor.send({ type: "OPEN", at: 7, ask, ...review });
  return { actor, answer, went, say: (label: string) => say({ start: label }) };
}

test("opening a review shows each step as the server says it, then goes to its page", async () => {
  const { actor, answer, went, say } = opening();
  say("Reading the diff");
  expect(actor.getSnapshot().context).toMatchObject({ since: 7, steps: [{ label: "Reading the diff", done: false }] });
  answer.resolve({ id: "r1" });
  await waitFor(actor, (now) => now.matches("leaving"));
  expect(went).toEqual(["/r/r1/"]);
});

test("a link's review opens at the file and line it names", async () => {
  const { actor, answer, went } = opening();
  answer.resolve({ id: "r1", at: "?open=src/x.ts&line=12" });
  await waitFor(actor, (now) => now.matches("leaving"));
  expect(went).toEqual(["/r/r1/?open=src/x.ts&line=12"]);
});

test("a link is named by its repository, and its pull request's number", () => {
  expect(linkTitle("/github.com/acme/shop/pull/7/files")).toBe("acme/shop #7");
  expect(linkTitle("/gitlab.com/team/app/-/merge_requests/3")).toBe("team/app #3");
  expect(linkTitle("/github.com/acme/shop.git")).toBe("acme/shop");
  expect(linkTitle("/github.com/acme/shop/blob/main/x.ts")).toBe("acme/shop");
});

test("a review left while it opens takes you nowhere, and says when it is there", async () => {
  let late = 0;
  const { actor, answer, went } = opening({ onOpenedLate: () => late++ });
  actor.send({ type: "LEAVE" });
  answer.resolve({ id: "r1" });
  await answer.promise;
  expect([actor.getSnapshot().value, went, late]).toEqual(["closed", [], 1]);
});

test("a review that doesn't open says why, and can be opened again", async () => {
  const failed: unknown[] = [];
  const { actor, answer } = opening({ onFail: (error) => failed.push(error) });
  const gone = new Error("gone");
  answer.reject(gone);
  await waitFor(actor, (now) => now.matches("failed"));
  expect([failed, actor.getSnapshot().context.error]).toEqual([[gone], gone]);
  actor.send({ type: "OPEN", at: 9, ask: () => new Promise(noop) });
  expect(actor.getSnapshot().value).toBe("opening");
});
