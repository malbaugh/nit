import { expect, test } from "../test.ts";

test("the sidebar narrows the list to a repository or a queue, a reload keeps it, and an empty one leads back", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = new URL(await browser.url()).pathname;
  await app.open(nit.url);
  const row = browser.locator(`a[href$="${review}"]`);
  const place = (name: string | RegExp) =>
    screen.getByRole("navigation", { name: "Reviews shown" }).getByRole("button", { name });
  await expect(row).toBeVisible();
  // nit keeps what it read for 30 seconds: a pull request waiting in the test before this one may still be listed.
  await screen.getByRole("button", { name: /^Refresh/ }).click();
  await expect(place(/^For review$/)).toBeVisible();

  await place(/^For review/).click();
  await expect(row).toBeHidden();
  await browser.reload();
  await expect(place(/^For review/)).toHaveAttribute("aria-current", "page");

  await screen.getByRole("button", { name: "Show all reviews" }).click();
  await row.hover();
  await browser.keyboard.press("e");
  await expect(row).toBeHidden();

  await place(/^Archived/).click();
  await expect(row).toBeVisible();
});

test("a repository you archive leaves every list, stays out after a reload, and comes back from where it went", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await shop.review(repo);
  const review = new URL(await browser.url()).pathname;
  await app.open(nit.url);
  const row = browser.locator(`a[href$="${review}"]`);
  await expect(row).toBeVisible();
  const places = screen.getByRole("navigation", { name: "Reviews shown" });
  const { name } = repo;
  const place = browser.locator(`[data-repo="${name}"]`);

  // The browser driver has no second mouse button: this is the event one sends.
  await browser.evaluate((of: string) => {
    const at = document.querySelector(`[data-repo="${of}"] button`)!;
    const { left, bottom } = at.getBoundingClientRect();
    return at.dispatchEvent(
      new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        button: 2,
        clientX: left + 40,
        clientY: bottom - 8,
      }),
    );
  }, name);
  await screen.getByRole("menuitem", { name: "Archive repository" }).click();
  await expect(place).toBeHidden();
  await expect(row).toBeHidden();
  await browser.reload();
  await places.getByRole("button", { name: "Archived repositories, 1" }).click();
  await expect(row).toBeHidden();

  await place.hover();
  await place.getByRole("button", { name: /^Bring back/ }).click();
  await expect(row).toBeVisible();

  await places.getByRole("button", { name: "Repositories" }).click();
  await expect(place).toBeHidden();
  await browser.reload();
  await expect(row).toBeVisible();
  await expect(place).toBeHidden();
});
