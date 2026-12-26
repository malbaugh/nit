import { chmodSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "../test.ts";

test("a change with no lines says what it did: a rename, a permission, a binary, an empty file", async ({
  shop,
  page,
}) => {
  const repo = await shop.open({ "src/tax.ts": "export const rate = 1;\n", "run.sh": "echo hi\n" }, { "a.ts": "a\n" });
  repo.git("mv", "src/tax.ts", "src/vat.ts");
  chmodSync(join(repo.dir, "run.sh"), 0o755);
  writeFileSync(join(repo.dir, "data.bin"), Buffer.from([0, 1, 2, 0]));
  repo.commit({ "empty.ts": "" }, "Odd changes");
  await shop.refresh();

  const open = (name: string) => page.getByRole("treeitem", { name: new RegExp(name) }).click();
  await open("vat.ts");
  await expect(page.getByRole("heading", { name: "Renamed, with nothing changed inside" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("src/tax.ts");
  await open("run.sh");
  await expect(page.getByRole("heading", { name: "Made executable" })).toBeVisible();
  await open("data.bin");
  await expect(page.getByRole("heading", { name: "Binary file added" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("4 B");
  await open("empty.ts");
  await expect(page.getByRole("heading", { name: "Added, with nothing in it" })).toBeVisible();
  await page.getByRole("button", { name: /^Mark as viewed/ }).click();
  await expect(page.getByRole("heading", { name: "Added, with nothing in it" })).toBeHidden();
});
