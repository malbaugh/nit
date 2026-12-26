import { expect, test } from "../test.ts";

test("opening a pull request says what is being done, Esc goes back to the list, and its review takes over", async ({
  shop,
  nit,
  github,
  page,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = new URL(page.url()).pathname.split("/")[2];
  github.waiting.push({ number: 23, title: "Totals round to cents", repo: repo.name });
  await page.goto(nit.url);
  // nit keeps what it read for 30 seconds, and a test before this one may have opened the Launchpad.
  await page.getByRole("button", { name: /^Refresh/ }).click();
  const title = page.locator("[data-row] button[data-open]").filter({ hasText: "Totals round to cents#23" });

  // The first time it gets no further than its first step; the next, it opens.
  await page.evaluate((id) => {
    const real = window.fetch;
    const said = [
      '{"start":"Finding pull request #23"}\n',
      `{"done":"Finding pull request #23","detail":"feat → main","ms":600}\n{"id":"${id}"}\n`,
    ];
    let opens = 0;
    window.fetch = (asked, options) => {
      if (!String(asked).startsWith("/api/open?")) return real(asked, options);
      const lines = said.slice(0, ++opens).join("");
      return Promise.resolve(
        new Response(new ReadableStream({ start: (c) => c.enqueue(new TextEncoder().encode(lines)) })),
      );
    };
    return null;
  }, review);
  await title.click();
  await expect(page.locator(".loader")).toContainText("Finding pull request #23");
  await page.keyboard.press("Escape");
  await expect(page.locator(".loader")).toHaveCount(0);

  await title.click();
  await expect(page.getByRole("navigation", { name: "File path" })).toContainText("a.ts");
  await expect(page.locator(".loader")).toHaveCount(0);
  // Its page took the steps it was opened with, so a reload doesn't show them again.
  expect(await page.evaluate(() => sessionStorage.getItem("nit.opened"))).toBeNull();
});
