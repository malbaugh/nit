import { expect, lines, newLine, test } from "../test.ts";

test("copying lines dragged past the bottom of the screen copies every one, in order", async ({ shop, page }) => {
  await shop.open({ "total.ts": lines(300) }, { "total.ts": lines(300, (n) => `line ${n} changed`) });
  const from = (await newLine(page, 3).boundingBox())!;

  await page.mouse.move(from.x + 40, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + 60, from.y + from.height * 2);
  // The rows above scroll away, and the diff draws the ones it reaches. Line 191 comes up to the
  // middle of the screen, since a drag held near an edge keeps scrolling; each turn of the wheel
  // lands before the next.
  const line191 = newLine(page, 191);
  const scrolled = () => page.evaluate(() => document.querySelector("[data-diff-scroll]")!.scrollTop);
  while (!(await line191.isVisible()) || (await line191.boundingBox())!.y > 450) {
    const before = await scrolled();
    await page.mouse.wheel(0, 300);
    await expect.poll(scrolled).toBeGreaterThan(before);
  }
  const to = (await line191.boundingBox())!;
  await page.mouse.move(to.x + 80, to.y + to.height / 2);
  await page.mouse.up();
  await page.keyboard.press("ControlOrMeta+c");

  const copied = (await page.evaluate(() => navigator.clipboard.readText())).trimEnd().split("\n");
  expect(copied).toHaveLength(189);
  expect(copied[0]).toContain("line 3 changed");
  expect(copied.at(-1)).toContain("line 191 changed");
});
