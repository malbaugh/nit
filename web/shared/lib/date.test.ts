import { expect, test } from "bun:test";
import { CalendarDateTime, getLocalTimeZone } from "@internationalized/date";
import { isoOf, msOf, shortWhen } from "./date";

const at = (y: number, m: number, d: number, h = 12) =>
  new CalendarDateTime(y, m, d, h, 5).toDate(getLocalTimeZone()).getTime();

test("a moment is the clock today, the day this year, and has its year before that", () => {
  const now = at(2026, 3, 1, 18);
  expect(shortWhen(at(2026, 3, 1, 9), now)).toBe("09:05");
  expect(shortWhen(at(2026, 3, 1, 0), now)).toBe("00:05");
  expect(shortWhen(at(2026, 2, 28), now)).toBe("Feb 28");
  expect(shortWhen(at(2025, 12, 31), now)).toBe("Dec 31, 25");
});

test("a host's time is the same moment whatever offset it is written in", () => {
  expect(msOf("2026-12-25T10:00:00Z")).toBe(1798192800000);
  expect(msOf("2026-12-25T15:30:00.000+05:30")).toBe(1798192800000);
  expect(isoOf(1798192800123)).toBe("2026-12-25T10:00:00.123Z");
});
