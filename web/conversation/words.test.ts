import { expect, test } from "bun:test";
import { fencedLanguages } from "./words";

test("the languages of a text's code blocks are each found once, and a block with none isn't one", () => {
  const text = ["```ts", "a", "```", "~~~rust", "b", "~~~", "  ```ts", "c", "  ```", "```", "d", "```", "`js`"];
  expect(fencedLanguages(text.join("\n"))).toEqual(["ts", "rust"]);
});
