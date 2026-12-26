import { expect, test } from "bun:test";
import { indexBy, isIn, itemAt, oncePer } from "./memo";

test("an answer is worked out once per list, however many rows ask, and again for a new list", () => {
  let builds = 0;
  const total = oncePer((list: readonly number[]) => {
    builds++;
    return list.reduce((a, b) => a + b, 0);
  });
  const list = Array.from({ length: 13_000 }, (_, i) => i);
  for (const _ of list) expect(total(list)).toBe(84_493_500);
  expect(builds).toBe(1);
  total([...list]);
  expect(builds).toBe(2);
});

test("a key two items share keeps the first", () => {
  const by = indexBy(["a/x", "b/x", "a/y"], (p) => p.split("/")[0]);
  expect([...by]).toEqual([
    ["a", "a/x"],
    ["b", "b/x"],
  ]);
});

test("a row finds its item and whether a list names it, and nothing in a list there isn't", () => {
  const list = [
    { path: "src/a.ts", n: 1 },
    { path: "src/a.ts", n: 2 },
    { path: "src/b.ts", n: 3 },
  ];
  expect(itemAt(list, "src/a.ts")?.n).toBe(1);
  expect(isIn(["src/b.ts"], "src/b.ts")).toBe(true);
  expect(isIn(["src/b.ts"], "src/a.ts")).toBe(false);
  expect(itemAt(list, "gone.ts")).toBeUndefined();
  expect(itemAt(undefined, "src/1.ts")).toBeUndefined();
  expect(isIn(undefined, "src/1.ts")).toBe(false);
});
