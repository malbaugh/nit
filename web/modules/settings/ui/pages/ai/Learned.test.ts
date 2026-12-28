import { expect, test } from "bun:test";
import { lately } from "./Learned";

test("the last 30 days say what became of the proposals, and nothing when nothing did", () => {
  expect(lately({ accepted: 0, edited: 0, dismissed: 0, wrong: 0 })).toBe("");
  expect(lately({ accepted: 13, edited: 5, dismissed: 12, wrong: 7 })).toBe(
    "Last 30 days: 13 accepted as written · 5 edited · 12 dismissed, 7 as wrong",
  );
  expect(lately({ accepted: 0, edited: 0, dismissed: 2, wrong: 0 })).toBe("Last 30 days: 2 dismissed");
});
