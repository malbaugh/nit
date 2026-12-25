import { expect, test } from "bun:test";
import { mergedParts } from "./mergedParts";

const conflict = (ours: string, theirs: string) => ({
  ours,
  theirs,
  base: "",
  lines: [1, 1, 1] as [number, number, number],
});
const chunks = [
  { same: "a\nb\n" },
  conflict("c\n", "d\ne\nf\n"),
  { same: "g\n" },
  conflict("h\n", ""),
  { same: "i" },
] as Parameters<typeof mergedParts>[0];
const starts = (picks: Parameters<typeof mergedParts>[1]) => mergedParts(chunks, picks).parts.map((p) => p.start);

test("lines are numbered as the result has them, an open conflict counting as its first side", () => {
  expect(starts([null, null])).toEqual([1, 3, 4, 5, 6]);
  expect(starts([{ text: "d\ne\nf\n", how: "theirs" }, null])).toEqual([1, 3, 6, 7, 8]);
});

test("a conflict taken as nothing takes no lines", () => {
  expect(starts([null, { text: "", how: "theirs" }])).toEqual([1, 3, 4, 5, 5]);
});
