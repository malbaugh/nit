import type { Browser } from "@e2e-dev/web";
import { expect, lines, newLine, test } from "../test.ts";

const pay = (n: number) => `export const pay${n} = ${n};`;
const base = { "src/pay.ts": lines(1200, pay), "src/refund.ts": "refund\n" };
const feat = {
  "src/pay.ts": lines(1200, (n) => (n === 300 || n === 1100 ? `export const paid${n} = ${n * 2};` : pay(n))),
  "src/refund.ts": "refund in cents\n",
};

/** Every answer takes a moment, and the `late` ones longer: what isn't waited for or kept a place moves the page. */
const slowly = (browser: Browser, late: RegExp) =>
  browser.route(/\/api\/(?!live)/, async (route) => {
    await new Promise((resolve) => setTimeout(resolve, late.test(route.request.url) ? 200 : 20));
    await route.continue();
  });

/** How far things have moved on the page since it opened, as the browser counts it, and what did. */
const shifts = (browser: Browser) =>
  browser.evaluate(
    () =>
      new Promise<{ total: number; moved: string[] }>((done) => {
        type Shift = PerformanceEntry & { value: number; sources: { node: Node | null }[] };
        const seen: Shift[] = [];
        const watch = new PerformanceObserver((list) => seen.push(...(list.getEntries() as Shift[])));
        watch.observe({ type: "layout-shift", buffered: true });
        // Long enough for the last answers a page draws from.
        setTimeout(() => {
          watch.disconnect();
          done({
            total: Math.round(seen.reduce((sum, s) => sum + s.value, 0) * 1000) / 1000,
            moved: seen
              .filter((s) => s.value > 0.0005)
              .flatMap((s) => s.sources.map(({ node }) => (node?.textContent ?? "").slice(0, 40))),
          });
        }, 1_000);
      }),
  );

const STILL = { total: 0, moved: [] };

test("nothing moves as a review you were in opens again, on its Overview or a file with comments", async ({
  shop,
  github,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo(base, feat);
  github.description = "**Totals** round once.\n\n```ts\nconst total: number = 1;\n```";
  github.threads.push({
    id: "t1",
    path: "src/pay.ts",
    line: 300,
    body: "Which pay?\n\nIt reads twice.",
    author: "ann",
  });
  await shop.review(repo);
  const review = await browser.evaluate(() => location.origin + location.pathname);
  await slowly(browser, /rating|github|pull/);

  await app.open(`${review}?panel=pr`);
  await expect(screen.getByRole("region", { name: "Review effort" })).toContainText("refund.ts");
  expect(await shifts(browser)).toEqual(STILL);

  await app.open(`${review}?file=src/pay.ts&line=300`);
  await expect(browser.locator("[data-message-layer]")).toContainText("It reads twice.");
  expect(await shifts(browser)).toEqual(STILL);
});

test("nothing moves as home opens, whatever is waiting for your review", async ({
  shop,
  github,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo(base, feat);
  github.waiting.push({ number: 21, title: "Totals round to cents" });
  await shop.review(repo);
  await app.open(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  await screen.getByRole("button", { name: /^Refresh/ }).click();
  const waiting = screen.getByRole("button", { name: /Totals round to cents #21/ });
  await expect(waiting).toBeVisible();

  // What Refresh found is there on the next load too.
  await app.open(nit.url);
  await expect(waiting).toBeVisible();

  // As the first time: nothing in the browser to draw it from.
  await browser.evaluate(
    () =>
      new Promise<null>((done, fail) => {
        const opening = indexedDB.open("nit", 1);
        opening.onerror = () => fail(opening.error);
        opening.onsuccess = () => {
          const clearing = opening.result.transaction("queries", "readwrite");
          clearing.objectStore("queries").clear();
          clearing.oncomplete = () => done(null);
        };
      }),
  );
  await slowly(browser, /waiting/);
  await app.open(nit.url);
  await expect(waiting).toBeVisible();
  expect(await shifts(browser)).toEqual(STILL);
});

test("a link to a folded line has it on screen from the first frame with code", async ({
  shop,
  app,
  screen,
  browser,
}) => {
  await shop.open(base, feat);
  const review = await browser.evaluate(() => location.origin + location.pathname);
  await slowly(browser, /file|symbols/);
  // After each painted frame with code in it, whether line 600 is one on screen.
  await browser.addInitScript(() => {
    const frames: boolean[] = [];
    Object.assign(window, { frames });
    const painted = new MessageChannel();
    painted.port1.onmessage = () => {
      const code = document.querySelector("[data-diff-scroll]");
      const root = code?.querySelector("diffs-container")?.shadowRoot;
      if (!code || !root?.querySelector("[data-line]")) return;
      const line = root.querySelector('[data-additions] [data-line="600"]')?.getBoundingClientRect();
      const box = code.getBoundingClientRect();
      frames.push(!!line && line.top >= box.top && line.bottom <= box.bottom);
    };
    const step = () => {
      painted.port2.postMessage(null);
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
  await app.open(`${review}?file=src/pay.ts&line=600`);
  await expect(screen.getByRole("navigation", { name: "File path" })).toContainText("pay.ts");
  await expect(newLine(browser, 600)).toBeVisible();
  const frames = await browser.evaluate(() => (window as unknown as { frames: boolean[] }).frames);
  expect(frames.length).toBeGreaterThan(0);
  expect(frames).not.toContain(false);
});

test("the go-to box doesn't shrink and grow again while its first search is on the way", async ({
  shop,
  screen,
  browser,
}) => {
  await shop.open(base, feat);
  await slowly(browser, /files|search|definition/);
  await browser.keyboard.press("Meta+K");
  const list = browser.locator("#palette-list");
  await expect(list).toBeVisible();
  // Each height it is painted at, once until it changes.
  await browser.evaluate(() => {
    const heights: number[] = [];
    Object.assign(window, { heights });
    const painted = new MessageChannel();
    painted.port1.onmessage = () => {
      const height = document.querySelector<HTMLElement>("#palette-list")?.offsetHeight;
      if (height && height !== heights.at(-1)) heights.push(height);
    };
    const step = () => {
      painted.port2.postMessage(null);
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
    return null;
  });
  await screen.getByRole("combobox").fill("pay1");
  await expect(list).toContainText("In the code");
  const heights = await browser.evaluate(() => (window as unknown as { heights: number[] }).heights);
  expect(heights.length).toBeLessThanOrEqual(2);
});
