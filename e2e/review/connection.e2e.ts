import { expect, test } from "../test.ts";

test("while nit isn't answering, a card at the bottom centre of every screen says how to start it, until it answers", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "pay.ts": "pay\n" }, { "pay.ts": "paid\n" });
  const card = screen.getByText("nit isn't answering");
  /** The page finds nit gone, and back: the server itself is shared by the worker's tests. */
  const gone = async () => {
    await browser.route(/\/api\//, (route) => route.abort());
    await browser.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(card).toBeVisible({ timeout: 10_000 });
  };
  const back = async () => {
    await browser.unroute(/\/api\//);
    await expect(card).toBeHidden({ timeout: 10_000 });
  };

  await gone();
  await expect(screen.getByText("Run nit in a terminal to start it.")).toBeVisible();
  const [box, bar, width] = [
    (await browser.locator(".connection").boundingBox())!,
    (await browser.locator("[data-foot-bar]").boundingBox())!,
    await browser.evaluate(() => innerWidth),
  ];
  expect(Math.abs(box.x + box.width / 2 - width / 2)).toBeLessThan(2);
  // Just above the status bar, and off it.
  expect(bar.y - box.y - box.height).toBeGreaterThan(0);
  expect(bar.y - box.y - box.height).toBeLessThan(40);
  await back();

  await app.open(`${nit.url}/settings?page=languages`);
  await gone();
  await back();
});
