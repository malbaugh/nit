import { expect, test } from "../test.ts";

test("Settings links to the docs site, at its page on Settings", async ({ shop, nit, page }) => {
  await shop.review(shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" }));
  await page.goto(`${nit.url}/settings`);

  const docs = page.getByRole("link", { name: /^Docs/ });
  await expect(docs).toHaveAttribute("href", "https://nit.sidwebworks.com/docs/settings/");
  await expect(docs).toHaveAttribute("target", "_blank");
});
