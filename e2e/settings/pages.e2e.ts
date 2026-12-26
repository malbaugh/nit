import { expect, test } from "../test.ts";

test("a link into Settings opens at its page, and the list follows as you scroll and goes where you pick", async ({
  shop,
  nit,
  page,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await page.goto(`${nit.url}/settings?page=language-servers`);
  const heading = (name: string) => page.getByRole("heading", { level: 2, name });
  /** Where a page's title is, from the top of what scrolls. */
  const top = async (name: string) => {
    const [title, main] = await Promise.all([heading(name).boundingBox(), page.getByRole("main").last().boundingBox()]);
    return title!.y - main!.y;
  };
  const listed = (name: string) => page.getByRole("button", { name, exact: true });

  await expect.poll(() => top("Language servers")).toBeLessThan(60);
  await expect(listed("Language servers")).toHaveAttribute("aria-current", "page");

  await heading("Language servers").hover();
  await page.mouse.wheel(0, -20_000);
  await expect(listed("Appearance")).toHaveAttribute("aria-current", "page");

  await listed("Diff").click();
  await expect.poll(() => top("Diff")).toBeLessThan(60);
  await expect(listed("Diff")).toHaveAttribute("aria-current", "page");
});

test("a reload in Settings opens on Settings, with no review before it, and stays as the review comes in", async ({
  shop,
  page,
}) => {
  const repo = shop.repo({ "pay.ts": "pay\n" }, { "pay.ts": "paid\n" });
  await shop.review(repo);
  const review = await page.evaluate(() => location.origin + location.pathname);
  let answer = () => {};
  const held = new Promise<void>((resolve) => {
    answer = resolve;
  });
  await page.route(/\/api\/review/, async (route) => {
    await held;
    await route.continue();
  });

  await page.goto(`${review}?file=pay.ts&panel=settings&page=connections`);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByRole("button", { name: /^Connections/ })).toHaveAttribute("aria-current", "page");
  await page.evaluate(() => document.querySelector('[role="dialog"]')!.toggleAttribute("data-first", true));

  answer();
  await expect(page.locator("[data-diff-scroll]")).toHaveCount(1);
  await expect(page.locator('[role="dialog"][data-first]')).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await expect(page.locator("[data-diff-scroll]")).toBeVisible();
});
