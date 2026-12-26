import { expect, test } from "bun:test";
import { fuzzyMatch } from "./fuzzy-match";

const FILES = [
  "web/conversation/review.ts",
  "web/platform/core/store.ts",
  "crates/nit-app/src/store.rs",
  "web/ai/AgentPanel.tsx",
  "web/conversation/PullRequest.tsx",
];
const find = (query: string) => fuzzyMatch(FILES, query, (f) => f).map((r) => r.item);

test("a word finds the names that hold it, not those with its letters here and there", () => {
  expect(find("store").toSorted()).toEqual(["crates/nit-app/src/store.rs", "web/platform/core/store.ts"]);
});

test("the starts of words find a name, as do its folder and name together", () => {
  expect(find("agpan")).toEqual(["web/ai/AgentPanel.tsx"]);
  expect(find("platstore")).toEqual(["web/platform/core/store.ts"]);
});

test("when nothing matches clearly, a name with a letter left out is still found", () => {
  expect(find("agntpnel")).toEqual(["web/ai/AgentPanel.tsx"]);
});
