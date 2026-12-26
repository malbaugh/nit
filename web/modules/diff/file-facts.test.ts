import { expect, test } from "bun:test";
import { fileFacts, namesakes, pathChange } from "./file-facts";

const file = (over: object) => fileFacts({ name: "a/run.sh", type: "change", mode: "100644", ...over });

test("a change with no lines says what it did", () => {
  const said = [
    file({ prevObjectId: "6e4efb8", newObjectId: "0d842b4" }),
    file({ type: "new", prevObjectId: "0000000", newObjectId: "da04a5f" }),
    file({ type: "deleted", prevObjectId: "da04a5f", newObjectId: "0000000" }),
    file({ type: "new", prevObjectId: "0000000", newObjectId: "e69de29" }),
    file({ mode: "100755", prevMode: "100644" }),
    file({ mode: "100644", prevMode: "100755" }),
    file({ type: "rename-pure", prevName: "a/go.sh", mode: undefined }),
    file({ type: "rename-pure", prevName: "b/run.sh", mode: undefined }),
  ];
  expect(said.map((s) => [s.title, s.isBinary])).toEqual([
    ["Binary file changed", true],
    ["Binary file added", true],
    ["Binary file deleted", true],
    ["Added, with nothing in it", false],
    ["Made executable", false],
    ["No longer executable", false],
    ["Renamed, with nothing changed inside", false],
    ["Moved, with nothing changed inside", false],
  ]);
});

test("a file says what happened to it, and an empty one what it is for", () => {
  const added = { type: "new", prevObjectId: "0000000", newObjectId: "e69de29" };
  expect(file(added).happened).toBe("added");
  expect(file({ type: "deleted", prevObjectId: "da04a5f", newObjectId: "0000000" }).happened).toBe("deleted");
  expect(file({ mode: "100755", prevMode: "100644" }).happened).toBe("mode");
  expect(file({ type: "rename-pure", prevName: "a/go.sh" }).happened).toBe("renamed");
  expect(file({ type: "rename-pure", prevName: "b/run.sh" }).happened).toBe("moved");
  expect(file(added).about).toBe("The file is empty, so there are no lines to review.");
  expect(file({ ...added, name: "app/__init__.py" }).about).toBe("It makes its folder a Python package.");
});

test("a renamed file that can now be run says both", () => {
  const both = file({ type: "rename-pure", prevName: "a/go.sh", mode: "100755", prevMode: "100644" });
  expect([both.from, both.runs]).toEqual(["a/go.sh", { before: false, after: true }]);
});

test("two paths differ in whole words, and share the rest", () => {
  expect(pathChange("src/tax.ts", "src/vat.ts")).toEqual({ from: ["src/", "tax", ".ts"], to: ["src/", "vat", ".ts"] });
  expect(pathChange("web/ui/Tabs.tsx", "web/review/Tabs.tsx")).toEqual({
    from: ["web/", "ui", "/Tabs.tsx"],
    to: ["web/", "review", "/Tabs.tsx"],
  });
  expect(pathChange("a/Tab.tsx", "a/ui/Tab.tsx")).toEqual({
    from: ["a/", "", "Tab.tsx"],
    to: ["a/", "ui/", "Tab.tsx"],
  });
  expect(pathChange("one.ts", "someone.ts")).toEqual({ from: ["", "one", ".ts"], to: ["", "someone", ".ts"] });
});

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
