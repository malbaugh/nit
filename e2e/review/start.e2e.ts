import { expect, test } from "../test.ts";

test("a review with no changes lists what else to review, and fills in by itself", async ({
  shop,
  screen,
  browser,
}) => {
  const repo = await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
  await expect(screen.getByText("two")).toBeVisible();
  repo.git("branch", "spike/rounding");
  repo.git("branch", "merged-already", "main");
  repo.git("reset", "-q", "--hard", "main");
  await shop.refresh();

  await expect(screen.getByRole("heading", { name: /^No changes against/ })).toBeVisible();
  const found = screen.getByRole("listbox", { name: "To review" });
  await expect(found.getByRole("option", { name: /spike\/rounding/ })).toBeVisible();
  await expect(found.getByRole("option", { name: /merged-already/ })).toBeHidden();

  // A name there is none of says so, in the same place.
  const field = screen.getByRole("combobox", { name: "Find something to review" });
  await field.fill("no-such-branch");
  await browser.keyboard.press("Enter");
  await expect(screen.getByRole("alert")).toContainText("no-such-branch");
  await field.fill("");

  repo.commit({ "b.ts": "new\n" }, "Something new");
  await expect(screen.getByRole("treeitem", { name: /b\.ts/ })).toBeVisible();

  repo.git("reset", "-q", "--hard", "main");
  await shop.refresh();
  await field.fill("rounding");
  await browser.keyboard.press("Enter");
  await expect(screen.getByRole("treeitem", { name: /a\.ts/ })).toBeVisible();
});

test("a page whose code doesn't arrive says so, and a reload brings it", async ({ shop, screen, browser }) => {
  await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
  await expect(screen.getByText("two")).toBeVisible();
  let isGone = true;
  await browser.route(/\/assets\/index-[^/]*\.js$/, async (route) => {
    if (isGone) await route.abort();
    else await route.continue();
  });
  await browser.reload();
  await expect(screen.getByRole("heading", { name: "nit didn't load" })).toBeVisible();
  await expect(screen.getByText("Loading nit")).toBeHidden();
  isGone = false;
  await screen.getByRole("button", { name: "Reload" }).click();
  await expect(screen.getByText("two")).toBeVisible();
});

test("a link to a file that isn't there offers the ones with its name", async ({ shop, screen, browser }) => {
  await shop.open({ "ui/Tabs.ts": "tabs\n" }, { "a.ts": "a\n" });
  const url = new URL(await browser.url());
  await browser.goto(`${url.origin}${url.pathname}?file=web/Tabs.ts`);
  await expect(screen.getByText("Tabs.ts isn't here")).toBeVisible();
  await screen.getByRole("region", { name: "Files with its name" }).getByRole("button").click();
  await expect(screen.getByText("tabs", { exact: true })).toBeVisible();
});
