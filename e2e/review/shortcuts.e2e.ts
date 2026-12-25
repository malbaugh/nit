import { expect, test } from "../test.ts";

test("the shortcuts sheet's keyboard names a key's shortcuts and finds them in the list", async ({
  shop,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
  await expect(screen.getByText("two")).toBeVisible();
  await browser.keyboard.press("Meta+/");
  const sheet = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
  await sheet.getByRole("button", { name: "Show what comes after g" }).click();
  await sheet.getByRole("button", { name: "g d: Go to definition" }).click();
  await expect(sheet.getByRole("button", { name: /^Go to definition/ })).toBeVisible();
  await expect(sheet.getByRole("button", { name: /^Find references/ })).toBeHidden();
});
