import { rmSync } from "node:fs";
import { expect, fileRow, test } from "../test.ts";

test("a link to a pull request opens its review, in the folder nit reviewed its repository in", async ({
  shop,
  nit,
  app,
  screen,
}) => {
  const repo = await shop.open({ "total.ts": "a\n" }, { "total.ts": "b\n" });

  // What nit://github.com/acme/…/pull/7 opens, once nit's Mac app has passed it on.
  await app.open(`${nit.url}/github.com/${repo.name}/pull/7/files`);

  await expect(screen.getByRole("button", { name: /^Pull request #7/ })).toBeVisible({ timeout: 15_000 });
  await expect(fileRow(screen, "total.ts")).toBeVisible();
});

test("a pull request whose folder you deleted is checked out again from the list", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = await shop.open({ "total.ts": "a\n" }, { "total.ts": "b\n" });
  // On another branch, so the pull request gets a folder of its own.
  repo.git("checkout", "-q", "main");
  await app.open(`${nit.url}/github.com/${repo.name}/pull/7`);
  const made = () => repo.git("worktree", "list", "--porcelain").match(/(?<=^worktree ).*/gm)?.[1] ?? "";
  await expect.poll(made, { timeout: 15_000 }).toBeTruthy();
  await expect(fileRow(screen, "total.ts")).toBeVisible({ timeout: 15_000 });
  const review = new URL(await browser.url()).pathname;
  rmSync(made(), { recursive: true });

  await app.open(nit.url);
  const row = browser.locator(`[data-row] a[href$="${review}"]`);
  await row.click();
  await expect(screen.getByRole("button", { name: /^Pull request #7/ })).toBeVisible({ timeout: 15_000 });
  await expect(fileRow(screen, "total.ts")).toBeVisible();

  // The one whose folder went has left the list.
  await browser.goto(nit.url);
  await expect(row).toBeVisible();
});

test("a link to a file opens it in nit's copy of the repository, at its line", async ({ shop, nit, app, screen }) => {
  const repo = await shop.open({ "src/total.ts": "a\nb\n" }, { "src/total.ts": "c\n" });
  nit.publish(repo);

  await app.open(`${nit.url}/github.com/${repo.name}/blob/main/src/total.ts#L2`);

  await expect(screen.getByRole("navigation", { name: "File path" })).toContainText("total.ts", { timeout: 15_000 });
  await expect(screen.getByText("b", { exact: true })).toBeVisible();
});

test("a link to a repository nit can't copy says why", async ({ shop, nit, app, screen }) => {
  await shop.open({ "total.ts": "a\n" }, { "total.ts": "b\n" });

  await app.open(`${nit.url}/github.com/acme/elsewhere/pull/3`);

  await expect(screen.getByText("acme/elsewhere #3 didn't open")).toBeVisible({ timeout: 15_000 });
  await expect(screen.getByText(/Couldn't copy acme\/elsewhere from github.com/)).toBeVisible();
  await expect(screen.getByRole("button", { name: "All reviews" })).toBeVisible();
});
