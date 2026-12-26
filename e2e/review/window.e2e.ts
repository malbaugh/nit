import { expect, test } from "../test.ts";

test("the pages, the panes and a repository with no changes are one window: nothing covers the code", async ({
  shop,
  page,
}) => {
  await shop.open(
    { "total.ts": "export const total = 1;\n", "docs/readme.md": "# Totals\n" },
    { "total.ts": "export const total = 2;\n" },
  );
  const files = page.getByRole("complementary", { name: "Files" });
  const beside = page.getByRole("complementary", { name: "Beside the code" });

  // Each page is one click away, and a reload stays on it.
  await page.getByRole("tab", { name: /^Commits/ }).click();
  await expect(page.getByRole("region", { name: "Commits" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("region", { name: "Commits" })).toBeVisible();
  await page.getByRole("tab", { name: /^Files/ }).click();

  // Comments and AI sit beside the code, and no dialog opens for them.
  await beside.getByRole("tab", { name: /^Comments/ }).click();
  await beside.getByRole("tab", { name: "AI" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A search result opens in the middle, and the results stay. What is typed right after the
  // shortcut is the search, not shortcuts of the page.
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await page.keyboard.type("Totals");
  await expect(page.getByRole("textbox", { name: "Search text" })).toHaveValue("Totals");
  await files.getByRole("button", { name: /Totals/ }).click();
  await expect(page.getByText("Not in this review")).toBeVisible();
  await expect(files.getByRole("button", { name: /Totals/ })).toBeVisible();
});
