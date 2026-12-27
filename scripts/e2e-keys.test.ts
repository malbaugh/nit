import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// nit's shortcuts are on Command on a Mac and Control elsewhere, and CI runs the browser tests on
// Linux: a test presses them as ControlOrMeta, so it passes on both.
test("the browser tests press nit's shortcuts as ControlOrMeta, never Meta alone", () => {
  const e2e = join(import.meta.dir, "..", "e2e");
  const pressed = [...new Bun.Glob("**/*.e2e.ts").scanSync(e2e)].flatMap((file) =>
    readFileSync(join(e2e, file), "utf8")
      .split("\n")
      .flatMap((line, i) => (/["'`]Meta\+/.test(line) ? [`${file}:${i + 1}`] : [])),
  );
  expect(pressed).toEqual([]);
});
