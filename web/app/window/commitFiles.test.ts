import { expect, test } from "bun:test";
import { openAtFirst } from "./commitFiles";

const file = (path: string, add: number) => ({ path, add, del: 0 });

test("a small commit is open whole, and a big one as far as it reads without a wait", () => {
  expect([...openAtFirst([file("a", 10), file("b", 20)])]).toEqual(["a", "b"]);
  expect([...openAtFirst([file("a", 10), file("b", 900), file("c", 1)])]).toEqual(["a"]);
});
