import { expect, test } from "bun:test";
import { commitWhen } from "./commitWhen";

const at = (y: number, m: number, d: number, h = 12) => new Date(y, m - 1, d, h, 5).getTime();

test("a commit's time is the clock today, the day this year, and has its year before that", () => {
  const now = at(2026, 3, 1, 18);
  expect(commitWhen(at(2026, 3, 1, 9), now)).toBe("09:05");
  expect(commitWhen(at(2026, 2, 28), now)).toBe("Feb 28");
  expect(commitWhen(at(2025, 12, 31), now)).toBe("Dec 31, 25");
});
