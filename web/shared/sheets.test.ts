import { expect, test } from "bun:test";
import { placeToSubmit } from "./sheets";
import type { State } from "./state/state";

const at = (github: unknown, web: unknown) => ({ github, data: { web } }) as Pick<State, "github" | "data">;

test("until GitHub answers, a branch on GitHub may have a pull request to submit to", () => {
  expect(placeToSubmit(at(null, { kind: "github", pr: null }))).toBe("box");
  expect(placeToSubmit(at(null, { kind: "gitlab", pr: null }))).toBe("comments");
  expect(placeToSubmit(at(null, null))).toBe("comments");
});

test("once it has, only a pull request nit has read is one to submit to", () => {
  expect(placeToSubmit(at({ status: "ready" }, { kind: "github", pr: null }))).toBe("box");
  expect(placeToSubmit(at({ status: "unavailable", reason: "" }, { kind: "github", pr: null }))).toBe("comments");
});

test("a pull request nit couldn't read opens the Overview, which says why, whenever GitHub answered", () => {
  const pr = { kind: "github", pr: 7 };
  expect(placeToSubmit(at({ status: "unavailable", reason: "" }, pr))).toBe("overview");
  expect(placeToSubmit(at({ status: "unavailable", reason: "", unanswered: true }, { kind: "github", pr: null }))).toBe(
    "overview",
  );
});
