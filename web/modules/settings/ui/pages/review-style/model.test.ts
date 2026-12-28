import { expect, test } from "bun:test";
import type { LearnedGroup } from "~/shared/server/nit";
import { groupSearchText, matchesQuery, recentTotal, share, splitGroups } from "./model";

const group = (label: string, told: boolean, extra: Partial<LearnedGroup> = {}): LearnedGroup => ({
  group: { label, severity: "important", fileKind: ".tsx" },
  kind: label === "issue" ? "Issues" : "Blocking issues",
  text: `${label} sentence`,
  examples: [{ text: `A ${label} example`, count: 1 }],
  next: told ? null : "Needs more dismissals",
  told,
  dismissed: 2,
  wrong: 1,
  accepted: 0,
  ...extra,
});

test("recent totals and shares add the three outcomes and stay safe when empty", () => {
  const recent = { accepted: 13, edited: 5, dismissed: 12, wrong: 7 };
  expect(recentTotal(recent)).toBe(30);
  expect(share(13, 30)).toBeCloseTo(43.333, 2);
  expect(share(0, 0)).toBe(0);
});

test("groups split into applied and still learning, keeping their order", () => {
  const told = group("issue", true);
  const learning = group("blocking", false);
  const learning2 = group("structure", false);
  expect(splitGroups([told, learning, learning2])).toEqual({ applied: [told], learning: [learning, learning2] });
  expect(splitGroups([])).toEqual({ applied: [], learning: [] });
});

test("settings search matches group fields, examples, counts and next steps, case-insensitively", () => {
  const g = group("blocking", false, {
    examples: [{ text: "This swagger was stale", count: 2 }],
    next: "Needs 1 more dismissal marked wrong",
  });
  expect(matchesQuery("", "anything")).toBe(true);
  expect(matchesQuery("swagger", ...groupSearchText(g))).toBe(true);
  expect(matchesQuery("learning", ...groupSearchText(g))).toBe(true);
  expect(matchesQuery("2×", ...groupSearchText(g))).toBe(false);
  expect(groupSearchText(g)).toContain(2);
  expect(matchesQuery("told", ...groupSearchText(g))).toBe(false);
  expect(matchesQuery("zzz", ...groupSearchText(g))).toBe(false);
});
