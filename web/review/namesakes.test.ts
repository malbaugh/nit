import { expect, test } from "bun:test";
import { namesakes } from "./namesakes";

test("a missing file's namesakes come closest folder first, then those of another extension", () => {
  const all = ["web/ui/Tabs.tsx", "docs/Tabs.tsx", "web/review/files/Tabs.tsx", "web/review/tabs.ts", "web/ui/Tab.tsx"];
  expect(namesakes("web/review/Tabs.tsx", all)).toEqual([
    "web/review/files/Tabs.tsx",
    "web/ui/Tabs.tsx",
    "docs/Tabs.tsx",
    "web/review/tabs.ts",
  ]);
  expect(namesakes("web/review/Gone.tsx", all)).toEqual([]);
});
