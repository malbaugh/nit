import { expect, test } from "bun:test";
import { merged } from "./Minimap";

test("marks that would cover one another are one, each side and the comments apart", () => {
  const given = [
    { side: "additions", top: 0.1, height: 0.001 },
    { side: "deletions", top: 0.1, height: 0.001 },
    { side: "additions", top: 0.103, height: 0.002 },
    { side: "note", top: 0.104, height: 0 },
    { side: "note", top: 0.105, height: 0 },
    { side: "additions", top: 0.5, height: 0.2 },
    { side: "additions", top: 0.55, height: 0.01 },
  ] as const;
  const marks = merged(given, 0.004);
  expect(marks.map((m) => [m.side, m.top, Number(m.height.toFixed(4))])).toEqual([
    ["additions", 0.1, 0.005],
    ["deletions", 0.1, 0.001],
    ["note", 0.104, 0],
    ["note", 0.105, 0],
    ["additions", 0.5, 0.2],
  ]);
  expect(given[0].height).toBe(0.001);
});

test("ten thousand one-line changes are no more marks than the minimap has room for", () => {
  const changes = Array.from({ length: 10_000 }, (_, i) => ({
    side: "additions" as const,
    top: i / 10_000,
    height: 0.00005,
  }));
  expect(merged(changes, 3 / 900).length).toBeLessThanOrEqual(300);
});
