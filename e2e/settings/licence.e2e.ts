import { expect, test } from "../test.ts";

test("a licence the keychain holds back is said once, asked for until it is answered, and then shown", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  let isHeld = true;
  let asks = 0;
  await browser.route(/\/api\/license(\?.*)?$/, async (route) => {
    asks++;
    const license = JSON.parse(await (await route.fetch()).text());
    await route.fulfill({
      json: { ...license, edition: { edition: "community", locked: "no-key" }, keychainWaiting: isHeld },
    });
  });
  await app.open(`${nit.url}/settings?page=pro`);
  const said = browser.locator(".toast").filter({ hasText: "may read its keychain" });
  await expect(said).toBeVisible();
  // Not known is not Community: it says neither, and offers no trial.
  await expect(screen.getByText("Community", { exact: true })).toHaveCount(0);
  await expect.poll(() => asks > 2).toBe(true);
  await expect(said).toHaveCount(1);

  isHeld = false;
  await expect(screen.getByText("Community", { exact: true }).first()).toBeVisible();
  await expect(screen.getByRole("link", { name: "Start free trial" }).first()).toBeVisible();
  const known = asks;
  await new Promise((resolve) => setTimeout(resolve, 2_500));
  expect(asks).toBe(known);
});

test("a review of a Community nit says what is Pro's, and Check again takes that away once a key works", async ({
  shop,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  const review = await browser.url();
  let isPro = false;
  await browser.route(/\/api\/license(\?.*)?$/, async (route) => {
    const license = JSON.parse(await (await route.fetch()).text());
    const edition = isPro ? { edition: "pro", reason: "local" } : { edition: "community", locked: "no-key" };
    await route.fulfill({ json: { ...license, edition } });
  });
  await app.open(review);
  const marked = screen.getByRole("button", { name: "Ask AI for a reading order · nit Pro" });
  await expect(marked).toBeVisible();
  await browser.keyboard.press("ControlOrMeta+,");
  await screen.getByRole("button", { name: "Upgrade to Pro" }).click();
  await expect(screen.getByRole("link", { name: "Start free trial" }).first()).toBeVisible();
  isPro = true;
  await screen.getByRole("button", { name: "Check again" }).last().click();
  await expect(screen.getByRole("link", { name: "Start free trial" })).toHaveCount(0);
  await browser.keyboard.press("Escape");
  await expect(marked).toHaveCount(0);
});
