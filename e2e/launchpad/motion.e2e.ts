import { expect, test } from "../test.ts";

test("a panel slides in for the pointer, with the page dimming in step, and is just there for a key", async ({
  shop,
  nit,
  page,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await page.goto(`${nit.url}/settings?page=about`);
  const button = page.getByRole("button", { name: "What's new" });
  const sheet = page.getByRole("dialog", { name: "What's new in nit" });
  const times = () =>
    page.evaluate(() =>
      [".sheet", ".veil"].map((part) => getComputedStyle(document.querySelector(part) as Element).transitionDuration),
    );

  await button.click();
  await expect(sheet).toBeVisible();
  expect(await times()).toEqual(["0.22s", "0.22s"]);
  // Esc is the sheet's once it has the keyboard; before that it is Settings'.
  await expect(sheet).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();

  await button.focus();
  await page.keyboard.press("Enter");
  await expect(sheet).toBeVisible();
  expect(await times()).toEqual(["0s", "0s"]);
});
