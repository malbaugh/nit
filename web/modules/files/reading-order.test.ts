import { expect, test } from "bun:test";
import type { Rating } from "~/shared/server/types";
import type { ChangedFile } from "./change-parts";
import { nextToRead, reasonsOf, stagesOf } from "./reading-order";

const file = (path: string, more: Partial<ChangedFile> = {}): ChangedFile => ({
  path,
  add: 5,
  del: 0,
  kind: "read",
  viewed: false,
  uses: 0,
  untested: 0,
  isBackdated: false,
  isAtRisk: false,
  flagged: 0,
  comments: 0,
  ...more,
});
const risky = (path: string, more: Partial<ChangedFile>) => file(path, { isAtRisk: true, ...more });
const pathsOf = (files: ChangedFile[]) => stagesOf(files).map((s) => s.files.map((f) => f.path));

test("what can break is read first, then the code, then what only needs a skim", () => {
  expect(
    pathsOf([
      file("a.test.ts", { kind: "tests", add: 900 }),
      file("code.ts"),
      risky("used.ts", { uses: 4 }),
      file("lock.yaml", { kind: "generated" }),
    ]),
  ).toEqual([["used.ts"], ["code.ts"], ["a.test.ts", "lock.yaml"]]);
});

test("of what can break, a migration out of order is first, then the most used, and what you viewed is last", () => {
  const files = [
    risky("untested.ts", { untested: 3 }),
    risky("done.ts", { uses: 90, viewed: true }),
    risky("some.ts", { uses: 4 }),
    risky("most.ts", { uses: 67 }),
    risky("late.sql", { isBackdated: true }),
  ];
  expect(pathsOf(files)[0]).toEqual(["late.sql", "most.ts", "some.ts", "untested.ts", "done.ts"]);
});

test("a large change groups its tests, docs and generated files, and a small one names them", () => {
  const tests = Array.from({ length: 4 }, (_, i) => file(`${i}.test.ts`, { kind: "tests" }));
  const code = Array.from({ length: 8 }, (_, i) => file(`${i}.ts`));
  expect(stagesOf([...tests, ...code])[2].groups.map((g) => [g.name, g.files.length])).toEqual([["Tests", 4]]);
  expect(stagesOf(tests)[2].groups).toEqual([]);
});

test("reading goes on at the first file on the list you haven't viewed, of those the file list shows", () => {
  const files = [risky("seen.ts", { uses: 9, viewed: true }), risky("hidden.ts", { uses: 3 }), file("next.ts")];
  expect(nextToRead(files, (p) => p !== "hidden.ts")).toBe("next.ts");
  expect(nextToRead([file("seen.ts", { viewed: true })], () => true)).toBeNull();
});

test("a reason names what is used only where the count is that name's own", () => {
  const rating = {
    risks: [{ kind: "callers", name: "LiveEvent", path: "types.rs", line: 1, removed: false, uses: 67, others: 0 }],
  } as unknown as Rating;
  const said = (f: ChangedFile) => reasonsOf(f, rating).map((r) => `${r.n} ${r.words}`);
  expect(said(risky("types.rs", { uses: 67, untested: 2 }))).toEqual(["67 places use LiveEvent", "2 untested"]);
  expect(said(risky("types.rs", { uses: 70 }))).toEqual(["70 places use it"]);
  expect(said(risky("live.rs", { uses: 1 }))).toEqual(["1 place uses it"]);
});
