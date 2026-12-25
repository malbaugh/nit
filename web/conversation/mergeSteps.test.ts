import { expect, test } from "bun:test";
import type { Check } from "../platform/types";
import { mergeSteps } from "./mergeSteps";

const check = (state: Check["state"]): Check => ({ name: state, state, url: null, summary: null }) as Check;
const gh = (over: object) =>
  ({ pr: { state: "OPEN" }, checks: [], decision: null, draft: false, ...over }) as unknown as Parameters<
    typeof mergeSteps
  >[0];
const said = (over: object, merge?: object) =>
  mergeSteps(gh(over), merge as Parameters<typeof mergeSteps>[1]).map((s) => `${s.id} ${s.state} ${s.said}`.trim());

test("a failed check comes before one still running", () => {
  expect(said({ checks: [check("pending"), check("failure"), check("success")] })[0]).toBe("checks stop 1 failed");
  expect(said({ checks: [check("pending"), check("success")] })[0]).toBe("checks running 1 running");
});

test("approved with green checks is ready to merge", () => {
  expect(said({ checks: [check("success")], decision: "APPROVED" })).toEqual([
    "checks done All passed",
    "review done Approved",
    "merge open Ready",
  ]);
});

test("a review the branch doesn't ask for holds nothing up", () => {
  expect(said({})).toEqual(["review open", "merge open Ready"]);
});

test("conflicts stop the merge, a draft and a missing review make it wait, and merged is done", () => {
  expect(said({ decision: "APPROVED" }, { conflicts: [{}, {}] }).at(-1)).toBe("merge stop 2 conflicts");
  expect(said({ draft: true }).at(-1)).toBe("merge open Still a draft");
  expect(said({ decision: "REVIEW_REQUIRED" }).at(-1)).toBe("merge open Waiting");
  expect(said({ pr: { state: "MERGED" } }).at(-1)).toBe("merge done Merged");
});
