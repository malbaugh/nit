import { expect, test } from "bun:test";
import { readShare, readWords } from "./ReadMark";

const read = (viewed: number, files: number) => ({ viewed, files, lines: 0, linesViewed: 0 });

test("the disc is empty until a file is viewed, then never looks empty", () => {
  expect(readShare(null)).toBe(0);
  expect(readShare(read(0, 1501))).toBe(0);
  expect(readShare(read(1, 1501))).toBe(0.12);
  expect(readShare(read(30, 60))).toBe(0.5);
  expect(readShare(read(60, 60))).toBe(1);
});

test("the mark says how far you got", () => {
  expect(readWords(null)).toBe("Not opened here yet");
  expect(readWords(read(0, 0))).toBe("No changes");
  expect(readWords(read(7, 60))).toBe("7 of 60 files viewed");
  expect(readWords(read(60, 60))).toBe("Every file viewed");
});
