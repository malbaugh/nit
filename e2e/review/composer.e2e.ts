import { expect, newLine, test } from "../test.ts";

test("a comment is written, previewed and kept from the keyboard, its suggestion beside it", async ({ shop, page }) => {
  await shop.open({ "a.ts": "const a = 1;\n" }, { "a.ts": "const a = 2;\n" });
  await newLine(page, 1).click();
  await page.keyboard.press("c");
  const box = page.getByRole("group", { name: "Comment draft" });
  await expect(box.getByRole("textbox", { name: "Comment" })).toBeFocused();
  await page.keyboard.type("Is **two** right?");

  // The suggestion is typed on the line itself, then shows in the comment.
  await page.keyboard.press("ControlOrMeta+Shift+s");
  await expect(page.getByRole("textbox", { name: "a.ts" })).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.type(" // was 1");
  await page.keyboard.press("ControlOrMeta+Enter");
  const suggestion = box.getByRole("region", { name: "Suggested change" });
  await expect(suggestion).toContainText("// was 1");

  await page.keyboard.press("ControlOrMeta+Shift+p");
  await expect(box.getByText("Is two right?")).toBeVisible();
  await expect(suggestion).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+p");
  await expect(box.getByRole("textbox", { name: "Comment" })).toBeFocused();

  await suggestion.getByRole("button", { name: "Remove" }).click();
  await expect(suggestion).toBeHidden();
  await page.keyboard.press("ControlOrMeta+Shift+p");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(box).toBeHidden();
  await expect(page.getByText("Is two right?")).toBeVisible();
});

test("the bar under a range of lines starts a comment on them with a click", async ({ shop, page }) => {
  await shop.open(
    { "a.ts": "const a = 1;\nconst b = 1;\nconst c = 1;\n" },
    { "a.ts": "const a = 2;\nconst b = 2;\nconst c = 2;\n" },
  );
  await newLine(page, 1).click();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await expect(page.getByText("3 lines", { exact: true })).toBeVisible();

  // Pressing the button keeps the lines selected: the click lands, and the comment is on all three.
  await page.getByRole("button", { name: "Comment", exact: true }).click();
  const box = page.getByRole("group", { name: "Comment draft" });
  await expect(box.getByRole("textbox", { name: "Comment" })).toBeFocused();
  await expect(box).toContainText("Lines 1–3");
});
