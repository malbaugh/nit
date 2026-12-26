import { expect, test } from "bun:test";
import type { RecentReview, Waiting } from "~/shared/server/nit";
import { changes } from "./entries";

const review = (id: string, files: number) =>
  ({ id, rating: null, progress: { files, viewed: 0, lines: files, linesViewed: 0 } }) as RecentReview;
const waiting = (...urls: string[]) => ({ pullRequests: urls.map((url) => ({ url })) }) as Waiting;

test("a refresh counts the reviews that say something new and the pull requests that weren't there", () => {
  const before = { reviews: [review("a", 1), review("b", 2)], waiting: waiting("pr/1") };
  expect(changes(before, before)).toBe(0);
  expect(changes(before, { ...before, reviews: [review("a", 1), review("b", 3)] })).toBe(1);
  expect(changes(before, { ...before, waiting: waiting("pr/1", "pr/2") })).toBe(1);
  // One that was posted or closed is off the list: nothing for you to look at.
  expect(changes(before, { ...before, waiting: waiting() })).toBe(0);
});
