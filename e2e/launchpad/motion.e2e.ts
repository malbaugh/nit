import { expect, test } from "../test.ts";

test("a panel slides in for the pointer, with the page dimming in step, and is just there for a key", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await app.open(`${nit.url}/settings?page=about`);
  const button = screen.getByRole("button", { name: "What's new" });
  const sheet = screen.getByRole("dialog", { name: "What's new in nit" });
  const times = () =>
    browser.evaluate(() =>
      [".sheet", ".veil"].map((part) => getComputedStyle(document.querySelector(part) as Element).transitionDuration),
    );

  await button.click();
  await expect(sheet).toBeVisible();
  expect(await times()).toEqual(["0.22s", "0.22s"]);
  await browser.keyboard.press("Escape");
  await expect(sheet).toBeHidden();

  await button.focus();
  await browser.keyboard.press("Enter");
  await expect(sheet).toBeVisible();
  expect(await times()).toEqual(["0s", "0s"]);
});
