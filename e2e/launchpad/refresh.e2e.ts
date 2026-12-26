import { expect, test } from "../test.ts";

test("Refresh reads the pull requests waiting for you again", async ({ shop, nit, github, app, screen }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  github.waiting.push({ number: 21, title: "Totals round to cents" });
  await shop.review(repo);
  await app.open(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  const refresh = screen.getByRole("button", { name: /^Refresh/ });
  await refresh.click();
  await expect(screen.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
  await expect(refresh).not.toHaveAttribute("aria-busy", "true");

  github.waiting.push({ number: 22, title: "Taxes by region" });
  await refresh.click();

  await expect(screen.getByRole("button", { name: /Taxes by region #22/ })).toBeVisible();
});

test("when GitHub doesn't answer, the Launchpad says so and keeps the last list", async ({
  shop,
  nit,
  github,
  app,
  screen,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  github.waiting.push({ number: 21, title: "Totals round to cents" });
  await shop.review(repo);
  await app.open(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  const refresh = screen.getByRole("button", { name: /^Refresh/ });
  await refresh.click();
  await expect(screen.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
  await expect(refresh).not.toHaveAttribute("aria-busy", "true");

  github.down = true;
  await refresh.click();

  await expect(screen.getByText("GitHub didn't answer")).toBeVisible();
  await expect(screen.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
});

test("Refresh reads a review's change again without opening it", async ({ shop, nit, app, browser, screen }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = new URL(await browser.url()).pathname;
  await app.open(nit.url);
  const row = browser.locator(`[data-row]:has(a[href$="${review}"])`);
  const refresh = screen.getByRole("button", { name: /^Refresh/ });
  await expect(row).toContainText("1 file");

  repo.write({ "b.ts": "new\n", "c.ts": "new\n" });
  await refresh.click();
  await expect(row).toContainText("3 files");
  await expect(screen.getByText(/^\d+ changed$/)).toBeVisible();

  await refresh.click();
  await expect(screen.getByText("Up to date")).toBeVisible();
});
