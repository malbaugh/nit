import { expect, fileRow, test } from "../test.ts";

test("Space shows a review beside the list, and a file on its map opens the review there", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n", "b.ts": "b\n" }, { "a.ts": "a1\n", "b.ts": "b1\n" });
  await shop.review(repo);
  await expect(fileRow(screen, "b.ts")).toBeVisible();
  const review = new URL(await browser.url()).pathname;
  await app.open(nit.url);
  await browser.locator(`a[href$="${review}"]`).hover();
  await expect(screen.getByRole("region", { name: "The review you are on" })).toBeHidden();
  await browser.keyboard.press("Space");

  await screen.getByRole("button", { name: /^b\.ts, \+1 −1/ }).click();

  await expect(screen.getByRole("navigation", { name: "File path" })).toContainText("b.ts");
});

test("a click on a row shows the review beside the list, and one on its title opens it", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "a1\n" });
  await shop.review(repo);
  await expect(fileRow(screen, "a.ts")).toBeVisible();
  const review = new URL(await browser.url()).pathname;
  await app.open(nit.url);
  const beside = screen.getByRole("region", { name: "The review you are on" });

  await browser.locator(`[data-row]:has(a[href$="${review}"])`).click();
  await expect(beside).toContainText("Open review");
  expect(new URL(await browser.url()).pathname).toBe("/");

  await browser.locator(`a[href$="${review}"]`).click();
  await expect(fileRow(screen, "a.ts")).toBeVisible();
});

test("a pull request waiting for you shows its description before you open it", async ({
  shop,
  nit,
  github,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  github.waiting.push({ number: 21, title: "Totals round to cents", body: "Half a cent **rounds up**." });
  await shop.review(repo);
  await app.open(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  await screen.getByRole("button", { name: /^Refresh/ }).click();
  await browser.locator("[data-row]").filter({ hasText: "Totals round to cents#21" }).click();

  await expect(screen.getByRole("region", { name: "The review you are on" })).toContainText("rounds up");
});

test("a pull request that doesn't open says why, and the list stays", async ({
  shop,
  nit,
  github,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  // A number of its own: nit may still have the list a test before this one left.
  github.waiting.push({ number: 24, title: "Totals round to cents", repo: repo.name });
  await shop.review(repo);
  await app.open(nit.url);
  await screen.getByRole("button", { name: /^Refresh/ }).click();
  await screen.getByRole("button", { name: /Totals round to cents #24/ }).click();

  const toast = browser.locator(".toast").filter({ hasText: "#24 didn't open" });
  await expect(toast).toContainText("GitHub's answer wasn't one nit can read");
  await expect(screen.getByRole("textbox", { name: "Filter reviews" })).toBeVisible();
});
