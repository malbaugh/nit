import { expect, test } from "bun:test";
import { shortCount } from "./files";

test("a count in a file's row takes four characters at most", () => {
  const written = [0, 7, 999, 1000, 1240, 9949, 9950, 20_000, 999_499].map(shortCount);
  expect(written).toEqual(["0", "7", "999", "1k", "1.2k", "9.9k", "10k", "20k", "999k"]);
  expect(written.every((w) => w.length <= 4)).toBe(true);
});
