import { expect, test } from "../test.ts";

test("what the pointer reaches lights up at once, and only a press moves", async ({ shop, nit, app, browser }) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  await app.open(nit.url);
  await browser.locator("[data-row]").first().hover();
  // Of all that is drawn, only a control's size as you press it and an arrow's turn take any time.
  const slow = await browser.evaluate(() =>
    [...document.querySelectorAll("body *")]
      .map((el) => ({ look: el.getAttribute("class"), style: getComputedStyle(el) }))
      .filter(({ style }) => style.transitionDuration.split(", ").some((time) => time !== "0s"))
      .filter(({ style }) => !/^(scale|transform, translate, scale, rotate)$/.test(style.transitionProperty))
      .map(({ look, style }) => `${style.transitionProperty}: ${look}`),
  );
  expect(slow).toEqual([]);
});
