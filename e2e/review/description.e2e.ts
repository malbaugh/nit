import { expect, test } from "../test.ts";

const DESCRIPTION = [
  "Totals round to cents once, at the end.",
  "",
  "```text",
  `order total ${"-".repeat(40)}> round(cents) ${"-".repeat(40)}> invoice line, one per order`,
  "```",
  "",
  "```diff",
  "@@ -1,2 +1,2 @@",
  "-const total = lines.reduce((a, l) => a + round(l), 0);",
  "+const total = round(lines.reduce((a, l) => a + l, 0));",
  `+export const note = "${"a long line that wraps instead of running out of the panel ".repeat(3)}";`,
  " export default total;",
  "```",
].join("\n");

test("a description's diff block is coloured like the diff, and a wide block scrolls inside itself", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "total.ts": "total\n" }, { "total.ts": "total in cents\n" });
  github.description = DESCRIPTION;
  await shop.review(repo);
  await screen.getByRole("button", { name: /^Pull request #7/ }).click();
  const panel = screen.getByRole("dialog", { name: "Totals round to cents" });
  await expect(panel).toContainText("Totals round to cents once, at the end.");

  const added = browser.locator('pre.diff .line[data-kind="add"]');
  const removed = browser.locator('pre.diff .line[data-kind="del"]');
  await expect(added).toHaveCount(2);
  await expect(removed).toHaveCount(1);
  await expect(browser.locator('pre.diff .line[data-kind="context"]')).toHaveText("export default total;");

  // A long diff line wraps: its block never scrolls sideways.
  await expect(browser.locator(".code-frame").nth(1)).not.toHaveAttribute("data-more-after");
  // Nothing in the panel runs past its edge: only a diagram scrolls, inside itself.
  expect(
    await browser.evaluate(() => {
      const body = document.querySelector(".doc")?.closest(".overflow-y-auto");
      return body ? body.scrollWidth - body.clientWidth : -1;
    }),
  ).toBe(0);

  // The wide block fades on the side that hides more: first the end, then, scrolled, the start.
  const wide = browser.locator(".code-frame").first();
  await expect(wide).toHaveAttribute("data-more-after", "true");
  await browser.evaluate(() => {
    const el = document.querySelector(".code-frame");
    if (el) el.scrollLeft = el.scrollWidth;
    return null;
  });
  await expect(wide).toHaveAttribute("data-more-before", "true");
  await expect(wide).not.toHaveAttribute("data-more-after");
});

test("a description is formatted the first time it's drawn, its code coloured", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "total.ts": "total\n" }, { "total.ts": "const total = 1;\n" });
  github.description = "**Totals** round once.\n\n```ts\nconst total: number = 1;\n```";
  await shop.review(repo);
  // What the panel shows in each frame from here on, each state once.
  await browser.evaluate(() => {
    const states: string[] = [];
    Object.assign(window, { states });
    const look = () => {
      const panel = document.querySelector('[role="dialog"]');
      const state =
        panel &&
        `${panel.textContent?.includes("**Totals**") ? "as written" : "formatted"}, ${
          panel.querySelector('[data-code] [style*="--"]') ? "coloured" : "plain"
        }`;
      if (state && state !== states.at(-1)) states.push(state);
      requestAnimationFrame(look);
    };
    look();
    return null;
  });
  await screen.getByRole("button", { name: /^Pull request #7/ }).click();
  await expect(browser.locator('[role="dialog"] [data-code]')).toBeVisible();
  expect(await browser.evaluate(() => (window as unknown as { states: string[] }).states)).toEqual([
    "formatted, coloured",
  ]);
});
