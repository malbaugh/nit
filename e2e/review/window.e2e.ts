import { expect, test } from "../test.ts";

test("the pages, the panes and a repository with no changes are one window: nothing covers the code", async ({
  shop,
  screen,
  browser,
}) => {
  await shop.open(
    { "total.ts": "export const total = 1;\n", "docs/readme.md": "# Totals\n" },
    { "total.ts": "export const total = 2;\n" },
  );
  const files = screen.getByRole("complementary", { name: "Files" });
  const beside = screen.getByRole("complementary", { name: "Beside the code" });

  // Each page is one click away, and a reload stays on it.
  await screen.getByRole("tab", { name: /^Commits/ }).click();
  await expect(screen.getByRole("region", { name: "Commits" })).toBeVisible();
  await browser.reload();
  await expect(screen.getByRole("region", { name: "Commits" })).toBeVisible();
  await screen.getByRole("tab", { name: /^Files/ }).click();

  // Comments and AI sit beside the code, and no dialog opens for them.
  await beside.getByRole("tab", { name: /^Comments/ }).click();
  await beside.getByRole("tab", { name: "AI" }).click();
  await expect(screen.getByRole("dialog")).toHaveCount(0);

  // A search result opens in the middle, and the results stay. What is typed right after the
  // shortcut is the search, not shortcuts of the page.
  await browser.keyboard.press("ControlOrMeta+Shift+f");
  await browser.keyboard.type("Totals");
  await expect(screen.getByRole("textbox", { name: "Search text" })).toHaveValue("Totals");
  await files.getByRole("button", { name: /Totals/ }).click();
  await expect(screen.getByText("Not in this review")).toBeVisible();
  await expect(files.getByRole("button", { name: /Totals/ })).toBeVisible();
});
