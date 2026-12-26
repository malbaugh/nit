import { expect, newLine, test } from "../test.ts";

test("a comment is written, previewed and kept from the keyboard, its suggestion beside it", async ({
  shop,
  browser,
  screen,
}) => {
  await shop.open({ "a.ts": "const a = 1;\n" }, { "a.ts": "const a = 2;\n" });
  await newLine(browser, 1).click();
  await browser.keyboard.press("c");
  const box = screen.getByRole("group", { name: "Comment draft" });
  await expect(box.getByRole("textbox", { name: "Comment" })).toBeFocused();
  await browser.keyboard.type("Is **two** right?");

  // The suggestion is typed on the line itself, then shows in the comment.
  await browser.keyboard.press("ControlOrMeta+Shift+s");
  await expect(screen.getByRole("textbox", { name: "a.ts" })).toBeFocused();
  await browser.keyboard.press("End");
  await browser.keyboard.type(" // was 1");
  await browser.keyboard.press("ControlOrMeta+Enter");
  const suggestion = box.getByRole("region", { name: "Suggested change" });
  await expect(suggestion).toContainText("// was 1");

  await browser.keyboard.press("ControlOrMeta+Shift+p");
  await expect(box.getByText("Is two right?")).toBeVisible();
  await expect(suggestion).toBeVisible();
  await browser.keyboard.press("ControlOrMeta+Shift+p");
  await expect(box.getByRole("textbox", { name: "Comment" })).toBeFocused();

  await suggestion.getByRole("button", { name: "Remove" }).click();
  await expect(suggestion).toBeHidden();
  await browser.keyboard.press("ControlOrMeta+Shift+p");
  await browser.keyboard.press("ControlOrMeta+Enter");
  await expect(box).toBeHidden();
  await expect(screen.getByText("Is two right?")).toBeVisible();
});
