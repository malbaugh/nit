import { expect, newLine, test } from "../test.ts";

test("references show under the line, by file, with the code around the one you're on; Enter opens it", async ({
  shop,
  page,
}) => {
  const price = "export function price() {\n  return 1;\n}\n";
  const cart = 'import { price } from "./price";\n\n// the cart adds it up\nexport const total = price() + 1;\n';
  await shop.open({ "price.ts": price, "cart.ts": cart }, { "price.ts": price.replace("1", "2"), "cart.ts": cart });
  await expect(newLine(page, 1)).toBeVisible();
  await newLine(page, 1).click();
  await page.keyboard.press("g");
  await page.keyboard.press("r");

  const card = page.getByRole("region", { name: "References" });
  const list = card.getByRole("listbox", { name: "References" });
  await expect(list).toContainText("cart.ts");
  await expect(list.getByRole("option").first()).toHaveAttribute("aria-selected", "true");

  // The last use: its file's code is beside the list, and the review stays where it was.
  for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowDown");
  const preview = card.getByRole("region", { name: "cart.ts:4" });
  await expect(preview).toContainText("the cart adds it up");
  await expect(page.getByRole("navigation", { name: "File path" })).toContainText("price.ts");

  await page.keyboard.press("Enter");
  await expect(page.getByRole("navigation", { name: "File path" })).toContainText("cart.ts");
});
