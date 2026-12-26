import { expect, test } from "bun:test";
import type { Check, Draft, Reply } from "~/shared/server/types";
import { draftsAsMarkdown, earlierOf, mergeSteps, titleOf, troubles } from "./review";

const d = (p: Partial<Draft>): Draft => ({
  id: "x",
  path: "a.ts",
  side: "additions",
  start: 1,
  end: 1,
  body: "",
  suggestion: null,
  anchor: [],
  createdAt: 0,
  updatedAt: 0,
  ...p,
});

test("drafts become one Markdown review, in file order, with suggestion blocks", () => {
  const md = draftsAsMarkdown(
    [
      d({ path: "b.ts", start: 4, end: 6, body: "nit: rename" }),
      d({ path: "a.ts", start: 2, end: 2, body: "why?", suggestion: "const x = 1;" }),
      d({ path: "a.ts", start: 0, end: 0, body: "whole file" }),
    ],
    ["a.ts", "b.ts"],
  );
  expect(md).toBe(
    [
      "### `a.ts`",
      "",
      "**File**",
      "",
      "whole file",
      "",
      "**Line 2**",
      "",
      "why?",
      "",
      "```suggestion",
      "const x = 1;",
      "```",
      "",
      "### `b.ts`",
      "",
      "**Lines 4–6**",
      "",
      "nit: rename",
      "",
    ].join("\n"),
  );
});

test("a suggestion with a fence of its own gets a longer one", () => {
  const md = draftsAsMarkdown([d({ suggestion: "```sh\nnit\n```" })], ["a.ts"]);
  expect(md).toContain("````suggestion\n```sh\nnit\n```\n````\n");
  expect(draftsAsMarkdown([d({ suggestion: "x" })], ["a.ts"])).toContain("```suggestion\nx\n```\n");
});

test("a finding's title keeps the underscores inside a name", () => {
  expect(titleOf("`checks_off` compares `NIT_NO_UPDATE_CHECK` to 1. More.")).toBe(
    "checks_off compares NIT_NO_UPDATE_CHECK to 1.",
  );
});

test("a finding's title drops Markdown's emphasis and its label", () => {
  expect(titleOf("issue: This is _very_ **bad** here.")).toBe("This is very bad here.");
});

const say = (from: Reply["from"], at: number): Reply => ({ from, body: `${at}`, at });

test("a long thread folds to your comment and the last exchange", () => {
  const thread = [say("agent", 1), say("you", 2), say("agent", 3), say("you", 4), say("agent", 5)];
  expect(earlierOf(thread).map((r) => r.at)).toEqual([1, 2, 3]);
  // Your turn last: the answer it is to stays with it.
  expect(earlierOf(thread.slice(0, 4)).map((r) => r.at)).toEqual([1, 2]);
  // One message in between isn't worth a line in its place.
  expect(earlierOf(thread.slice(0, 3))).toEqual([]);
});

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

test("what is wrong with a pull request: failed checks, changes asked for, conflicts; nothing once it is merged", () => {
  const of = (over: object, conflicts = 0) =>
    troubles(gh(over), { conflicts: Array(conflicts).fill({}) } as unknown as Parameters<typeof troubles>[1]);
  expect(of({ checks: [check("success"), check("pending")], decision: "REVIEW_REQUIRED" })).toEqual([]);
  expect(of({ checks: [check("failure"), check("failure")], decision: "CHANGES_REQUESTED" }, 1)).toEqual([
    "2 checks failed",
    "Changes requested",
    "1 merge conflict",
  ]);
  expect(of({ pr: { state: "MERGED" }, checks: [check("failure")] })).toEqual([]);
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
