import { expect, test } from "bun:test";
import {
  type Address,
  isCodeInAddress,
  panelOfPage,
  placeInAddress,
  placeOfPanel,
  readAddress,
  writeAddress,
} from "./address";

const NOWHERE: Address = {
  file: null,
  open: null,
  line: 0,
  side: "additions",
  isWhole: false,
  search: null,
  panel: null,
  page: null,
};

test("an address written is read back as the same place", () => {
  const address: Address = {
    ...NOWHERE,
    file: "src/a b.ts",
    line: 42,
    side: "deletions",
    isWhole: true,
    search: { query: "x+", regex: true, caseSensitive: false },
    panel: "settings",
    page: "ai",
  };
  expect(readAddress(writeAddress("", address))).toEqual(address);
});

test("a file's path keeps its slashes, and a bare flag has no equals sign", () => {
  expect(writeAddress("", { ...NOWHERE, file: "a/b.ts", isWhole: true })).toBe("?file=a/b.ts&whole");
});

test("parameters the address doesn't own are kept, its own are replaced", () => {
  expect(writeAddress("?debug&file=old.ts&line=3", { ...NOWHERE, open: "c/d.ts", line: 7 })).toBe(
    "?debug&open=c/d.ts&line=7",
  );
  expect(writeAddress("?file=old.ts", NOWHERE)).toBe("");
});

test("a file outside the review writes no side and isn't shown whole", () => {
  expect(writeAddress("", { ...NOWHERE, open: "x.ts", line: 1, side: "deletions", isWhole: true })).toBe(
    "?open=x.ts&line=1",
  );
});

test("a line that isn't a number is no line", () => {
  expect(readAddress("?file=a.ts&line=abc").line).toBe(0);
  expect(placeInAddress(readAddress("?file=a.ts&line=9&side=old"))).toEqual({
    path: "a.ts",
    line: 9,
    side: "deletions",
    isWhole: false,
  });
  expect(placeInAddress(readAddress("?open=a.ts"))).toBeNull();
});

test("the review's code is in the address unless a search or a panel other than Settings is", () => {
  expect(isCodeInAddress(readAddress("?file=a.ts&panel=settings"), "/r/1/")).toBe(true);
  expect(isCodeInAddress(readAddress("?panel=pr"), "/r/1/")).toBe(false);
  expect(isCodeInAddress(readAddress("?search=x"), "/r/1/")).toBe(false);
  expect(isCodeInAddress(readAddress(""), "/")).toBe(false);
});

test("each page in place of the code opens again from the panel word it is written as", () => {
  for (const page of ["overview", "commits", "files"] as const) {
    expect(placeOfPanel(panelOfPage(page)).page).toBe(page);
  }
  expect(placeOfPanel("toString")).toEqual({ page: "files" });
});
