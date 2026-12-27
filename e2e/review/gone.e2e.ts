import { rmSync } from "node:fs";
import { expect, test } from "../test.ts";

test("a review whose folder is gone opens in nit's window, which says why under its title bar and goes back to all reviews", async ({
  nit,
  shop,
  page,
}) => {
  const gone = await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  const address = page.url();
  // Read again only once nit has forgotten it: a review it still has open is drawn as it was.
  rmSync(gone.dir, { recursive: true, force: true });
  // Left first: an open review reloads itself when its nit goes, which would race the next page.
  await page.goto("about:blank");
  nit.restart();
  await shop.review(shop.repo({ "b.ts": "a\n" }, { "b.ts": "b\n" }));

  await page.goto(address);
  await expect(page.getByRole("heading", { name: "This review didn't open" })).toBeVisible();
  await expect(page.getByText("This review's folder is gone.", { exact: false })).toBeVisible();
  await expect(page.getByText("isn't there anymore", { exact: false })).toBeVisible();
  await expect(page.locator("header").first()).toBeVisible();
  // Nothing in it to submit or go to.
  await expect(page.getByRole("button", { name: /^Submit/ })).toHaveCount(0);

  await page.getByRole("button", { name: "All reviews" }).click();
  await expect(page).toHaveURL(`${nit.url}/`);
});
