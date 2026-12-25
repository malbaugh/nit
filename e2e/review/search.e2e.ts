import { expect, test } from "../test.ts";

test("a search lists what the change removed in its file, by the same rules as the rest", async ({
  shop,
  screen,
  browser,
}) => {
  await shop.open(
    { "a.ts": "const oldRate = 1;\nkeep\n", "b.ts": "use(oldRate);\n", "c.ts": "gone(oldRate);\n" },
    { "a.ts": "const newRate = 1;\nkeep\n", "b.ts": "use(oldRate);\nalso(oldRate);\n", "c.ts": "\n" },
  );
  await expect(screen.getByText("const newRate = 1;")).toBeVisible();
  await browser.keyboard.press("ControlOrMeta+Shift+f");
  await browser.keyboard.type("oldrate");
  const found = screen.getByRole("region", { name: "Search the repository" });
  await expect(found).toContainText("4 results in 3 files");
  await expect(found.getByRole("button", { name: /^Removed/ })).toHaveCount(2);
  await expect(found.getByRole("button", { name: /^Added/ })).toHaveCount(1);

  // Match case is asked of the removed lines too.
  await found.getByRole("button", { name: "Match case" }).click();
  await expect(found).toContainText("No results");
  await found.getByRole("button", { name: "Match case" }).click();

  // A removed line opens where it was.
  await found
    .getByRole("button", { name: /^Removed.*gone\(/ })
    .first()
    .click();
  await expect(screen.getByRole("navigation", { name: "File path" })).toContainText("c.ts");
});
