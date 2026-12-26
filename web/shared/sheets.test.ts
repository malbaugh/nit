import { expect, test } from "bun:test";
import { canSubmit } from "./sheets";
import type { State } from "./state/state";

const at = (github: unknown, web: unknown) => ({ github, data: { web } }) as Pick<State, "github" | "data">;

test("until GitHub answers, a branch on GitHub may have a pull request to submit to", () => {
  expect(canSubmit(at(null, { kind: "github", pr: null }))).toBe(true);
  expect(canSubmit(at(null, { kind: "gitlab", pr: null }))).toBe(false);
  expect(canSubmit(at(null, null))).toBe(false);
});

test("once it has, only a pull request nit has read is one to submit to", () => {
  expect(canSubmit(at({ status: "ready" }, { kind: "github", pr: null }))).toBe(true);
  expect(canSubmit(at({ status: "unavailable", reason: "" }, { kind: "github", pr: null }))).toBe(false);
});
