import type { Browser } from "@e2e-dev/web";
import { expect, test } from "../test.ts";

/** What the page asks nit from now on, as "GET /api/config", without which review it was about. */
async function asked(browser: Browser) {
  const all: string[] = [];
  await browser.route(/\/api\//, async (route) => {
    all.push(`${route.request.method} ${new URL(route.request.url).pathname.replace(/^\/r\/[^/]+/, "")}`);
    await route.continue();
  });
  return all;
}

/** Those asked for more than once: what a route loaded, its page must draw with. */
const twice = (all: string[]) =>
  [...new Set(all)].filter((one) => one.startsWith("GET") && all.filter((a) => a === one).length > 1);

test("home and Settings ask nit for each thing they show once", async ({ shop, nit, app, screen, browser }) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  const row = browser.locator(`a[href$="${new URL(await browser.url()).pathname}"]`);
  const all = await asked(browser);
  await app.open(nit.url);
  // Drawn as you rest on it: it is open already.
  await expect(row).toHaveAttribute("data-ready", "true");
  await new Promise((resolve) => setTimeout(resolve, 600));
  expect(twice(all)).toEqual([]);
  expect(all).toContain("GET /api/launchpad");

  all.length = 0;
  await app.open(new URL("/settings", nit.url).href);
  await expect(screen.getByRole("heading", { name: "Appearance" }).first()).toBeVisible();
  await new Promise((resolve) => setTimeout(resolve, 600));
  expect(twice(all)).toEqual([]);
  expect(all).toContain("GET /api/config");
});

test("a review that couldn't be archived stays listed, says why, and Try again archives it", async ({
  shop,
  nit,
  app,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  const row = browser.locator(`a[href$="${new URL(await browser.url()).pathname}"]`);
  await app.open(nit.url);
  let refusals = 1;
  await browser.route({ method: "POST", url: "**/api/launchpad/*/archive" }, async (route) => {
    if (refusals-- > 0) await route.fulfill({ status: 500, json: { error: "The disk is full" } });
    else await route.continue();
  });
  await row.hover();
  await browser.keyboard.press("e");
  const said = browser.locator(".toast").filter({ hasText: "The disk is full" });
  await expect(said).toBeVisible();
  await expect(row).toBeVisible();
  await said.getByText("Try again").click();
  await expect(row).toBeHidden();
});

test("a review drawn ahead of a click tells nit nothing until it is seen", async ({ shop, nit, app, browser }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = await browser.url();
  await app.open(nit.url);
  // The browser driver draws no page ahead: this is what such a page sees.
  await browser.addInitScript(() => {
    const page = window as typeof window & { isAhead: boolean; sockets: number };
    page.isAhead = true;
    page.sockets = 0;
    Object.defineProperty(document, "prerendering", { get: () => page.isAhead });
    const Real = window.WebSocket;
    window.WebSocket = class extends Real {
      constructor(url: string | URL) {
        super(url);
        page.sockets++;
      }
    };
  });
  const sockets = () => browser.evaluate(() => (window as typeof window & { sockets: number }).sockets);
  const all = await asked(browser);
  await app.open(review);
  await expect(browser.locator("diffs-container").first()).toBeVisible();
  expect(all.filter((a) => !a.startsWith("GET"))).toEqual([]);
  expect(await sockets()).toBe(0);

  await browser.evaluate(() => {
    (window as typeof window & { isAhead: boolean }).isAhead = false;
    document.dispatchEvent(new Event("prerenderingchange"));
    return null;
  });
  await expect.poll(sockets).toBe(1);
  expect(all).toContain("POST /api/focus");
});
