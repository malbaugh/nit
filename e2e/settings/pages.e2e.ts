import { expect, test } from "../test.ts";

test("a link into Settings opens at its page, and the list follows as you scroll and goes where you pick", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await app.open(`${nit.url}/settings?page=languages`);
  const page = (name: string) => screen.getByRole("heading", { level: 2, name });
  /** Where a page's title is, from the top of what scrolls. */
  const top = async (name: string) => {
    const [title, main] = await Promise.all([page(name).boundingBox(), screen.getByRole("main").last().boundingBox()]);
    return title!.y - main!.y;
  };
  const listed = (name: string) => screen.getByRole("button", { name, exact: true });

  await expect.poll(() => top("Languages")).toBeLessThan(60);
  await expect(listed("Languages")).toHaveAttribute("aria-current", "page");

  await page("Languages").hover();
  await browser.mouse.wheel(0, -20_000);
  await expect(listed("Appearance")).toHaveAttribute("aria-current", "page");

  await listed("Diff").click();
  await expect.poll(() => top("Diff")).toBeLessThan(60);
  await expect(listed("Diff")).toHaveAttribute("aria-current", "page");
});

test("a reload in Settings opens on Settings, with no review before it, and stays as the review comes in", async ({
  shop,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "pay.ts": "pay\n" }, { "pay.ts": "paid\n" });
  await shop.review(repo);
  const review = await browser.evaluate(() => location.origin + location.pathname);
  let answer = () => {};
  const held = new Promise<void>((resolve) => {
    answer = resolve;
  });
  await browser.route(/\/api\/review/, async (route) => {
    await held;
    await route.continue();
  });

  await app.open(`${review}?file=pay.ts&panel=settings&page=connections`);
  const settings = screen.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByRole("button", { name: /^Connections/ })).toHaveAttribute("aria-current", "page");
  await browser.evaluate(() => document.querySelector('[role="dialog"]')!.toggleAttribute("data-first", true));

  answer();
  await expect(browser.locator("[data-diff-scroll]")).toHaveCount(1);
  await expect(browser.locator('[role="dialog"][data-first]')).toBeVisible();
  await browser.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await expect(browser.locator("[data-diff-scroll]")).toBeVisible();
});
