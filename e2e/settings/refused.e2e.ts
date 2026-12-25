import { chmodSync } from "node:fs";
import { expect, test } from "../test.ts";

test("a setting nit can't save goes back and says why, and Try again saves it once it can", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await app.open(`${nit.url}/settings?page=diff`);
  const wrap = screen.getByRole("switch", { name: "Wrap long lines" });
  const before = await wrap.getAttribute("aria-checked");
  const said = browser.locator(".toast").filter({ hasText: "Couldn't save that setting" });
  chmodSync(nit.configDir, 0o555);
  try {
    await wrap.click();
    await expect(said).toBeVisible();
    await expect(wrap).toHaveAttribute("aria-checked", String(before));
  } finally {
    chmodSync(nit.configDir, 0o755);
  }
  await said.getByText("Try again").click();
  await expect(said).toBeHidden();
  await expect(wrap).toHaveAttribute("aria-checked", String(before !== "true"));
  // Put back as it was: the nit is shared by the worker's tests.
  await wrap.click();
  await expect(wrap).toHaveAttribute("aria-checked", String(before));
});
