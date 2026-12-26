import { expect, test } from "../test.ts";

test("Refresh reads the pull requests waiting for you again", async ({ shop, nit, github, page }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  github.waiting.push({ number: 21, title: "Totals round to cents" });
  await shop.review(repo);
  await page.goto(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  const refresh = page.getByRole("button", { name: /^Refresh/ });
  await refresh.click();
  await expect(page.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
  await expect(refresh).not.toHaveAttribute("aria-busy", "true");

  github.waiting.push({ number: 22, title: "Taxes by region" });
  await refresh.click();

  await expect(page.getByRole("button", { name: /Taxes by region #22/ })).toBeVisible();
});

test("when GitHub doesn't answer, the Launchpad says so and keeps the last list", async ({
  shop,
  nit,
  github,
  page,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  github.waiting.push({ number: 21, title: "Totals round to cents" });
  await shop.review(repo);
  await page.goto(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  const refresh = page.getByRole("button", { name: /^Refresh/ });
  await refresh.click();
  await expect(page.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
  await expect(refresh).not.toHaveAttribute("aria-busy", "true");

  github.down = true;
  await refresh.click();

  await expect(page.getByText("GitHub didn't answer")).toBeVisible();
  await expect(page.getByRole("button", { name: /Totals round to cents #21/ })).toBeVisible();
});

test("Refresh reads a review's change again without opening it", async ({ shop, nit, page }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = new URL(page.url()).pathname;
  await page.goto(nit.url);
  const row = page.locator(`[data-row]:has(a[href$="${review}"])`);
  const refresh = page.getByRole("button", { name: /^Refresh/ });
  await expect(row).toContainText("1 file");

  repo.write({ "b.ts": "new\n", "c.ts": "new\n" });
  await refresh.click();
  await expect(row).toContainText("3 files");
  await expect(page.getByText(/^\d+ changed$/)).toBeVisible();

  await refresh.click();
  await expect(page.getByText("Up to date")).toBeVisible();
});
