import type { Browser } from "@e2e-dev/web";
import type { Screen } from "e2e";
import { expect, newLine, type Shop, test } from "../test.ts";

const SUMMARY = "Reads well.";

/** A pull request with one pending comment, its review written and ready to submit. */
async function writeReview({ shop, browser, screen }: { shop: Shop; browser: Browser; screen: Screen }) {
  await shop.open({ "total.ts": "total\n" }, { "total.ts": "total in cents\n" });
  await newLine(browser, 1).click();
  await browser.keyboard.press("c");
  await browser.keyboard.type("Why cents?");
  await browser.keyboard.press("ControlOrMeta+Enter");
  await browser.keyboard.press("ControlOrMeta+Shift+Enter");
  const summary = screen.getByRole("textbox", { name: "Review summary" });
  await summary.fill(SUMMARY);
  return { summary, submit: screen.getByRole("dialog").getByRole("button", { name: /^(Submit review|Try again)/ }) };
}

/** GitHub keeps what `what` names waiting until the returned function is called. */
function hold<K extends string>(github: Record<K, Promise<void> | null>, what: K) {
  let release = () => {};
  github[what] = new Promise((done) => {
    release = done;
  });
  return () => release();
}

test("a review GitHub refuses says why in the box, keeps the summary, and Try again posts it", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  await shop.open({ "total.ts": "total\n" }, { "total.ts": "total in cents\n" });
  github.refuseReview = "Resource not accessible by personal access token";
  await browser.keyboard.press("ControlOrMeta+Shift+Enter");
  const summary = screen.getByRole("textbox", { name: "Review summary" });
  await summary.fill("Reads well.");
  await screen
    .getByRole("dialog")
    .getByRole("button", { name: /^Submit review/ })
    .click();

  const said = screen.getByRole("alert").filter({ hasText: "Not posted." });
  await expect(said).toContainText("Resource not accessible by personal access token");
  await expect(said).toContainText("Your text is kept.");
  await expect(summary).toHaveValue("Reads well.");

  github.refuseReview = null;
  await screen.getByRole("button", { name: /^Try again/ }).click();
  await expect(said).toBeHidden();
  await expect(screen.getByText("Review posted on #7")).toBeVisible();
  expect(github.reviews).toEqual([{ event: "COMMENT", body: SUMMARY }]);
});

test("a review submitted twice while GitHub takes its time posts once", async ({ shop, github, screen, browser }) => {
  const { submit, summary } = await writeReview({ shop, browser, screen });
  const release = hold(github, "holdReview");
  await submit.click();
  await summary.press("ControlOrMeta+Enter");
  await summary.press("ControlOrMeta+Enter");
  release();
  await expect(screen.getByText("Review posted on #7")).toBeVisible();
  expect(github.reviews).toEqual([{ event: "COMMENT", body: SUMMARY }]);
  expect(github.threads.map((t) => t.body)).toEqual(["Why cents?"]);
});

test("a page reloaded while its review posts leaves nothing half done: the review is up, the comment no longer pending", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const { submit } = await writeReview({ shop, browser, screen });
  const release = hold(github, "holdReview");
  await submit.click();
  await expect.poll(() => github.threads.length).toBe(1);
  await browser.reload();
  await expect(screen.getByRole("navigation", { name: "File path" })).toBeVisible();
  release();
  await expect.poll(() => github.reviews.length).toBe(1);
  await browser.reload();
  await expect(screen.getByText("Why cents?")).toBeVisible();
  await expect(screen.getByText(/^Pending/)).toBeHidden();
  expect(github.threads).toHaveLength(1);
});

test("a review whose answer is lost is found on GitHub, and isn't offered again", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const { submit } = await writeReview({ shop, browser, screen });
  await browser.route(/\/api\/github\/review$/, async (route) => {
    await route.fetch();
    await route.abort();
  });
  await submit.click();
  await expect(screen.getByText("Review posted on #7")).toBeVisible();
  await expect(submit).toBeHidden();
  expect(github.reviews).toHaveLength(1);
});

test("a review that never got an answer says it may have posted, and keeps the text", async ({
  shop,
  screen,
  browser,
}) => {
  const { submit, summary } = await writeReview({ shop, browser, screen });
  await browser.route(/\/api\/github\/review$/, (route) => route.abort());
  await submit.click();
  const said = screen.getByRole("alert").filter({ hasText: "This may have posted." });
  await expect(said).toContainText("Check the pull request before you try again.");
  await expect(summary).toHaveValue(SUMMARY);
});

test("a verdict GitHub refuses is said in the box, with the summary kept", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const { submit, summary } = await writeReview({ shop, browser, screen });
  github.refuseVerdict = "Can not approve your own pull request";
  await submit.click();
  const said = screen.getByRole("alert").filter({ hasText: "Not published." });
  await expect(said).toContainText("Can not approve your own pull request");
  await expect(summary).toHaveValue(SUMMARY);
  expect(github.reviews).toEqual([]);
});

test("the box asked for before nit has read the pull request opens once it has", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const repo = shop.repo({ "total.ts": "total\n" }, { "total.ts": "total in cents\n" });
  const release = hold(github, "holdRead");
  await shop.review(repo);
  await browser.keyboard.press("ControlOrMeta+Shift+Enter");
  await expect(screen.getByRole("dialog")).toBeHidden();
  release();
  await expect(screen.getByRole("textbox", { name: "Review summary" })).toBeVisible();
});

test("Submit is green, and stays green with what is wrong said in its box once a check has failed", async ({
  shop,
  github,
  screen,
  browser,
}) => {
  const button = screen.getByRole("button", { name: /^Submit review/ }).first();
  /** Green, as painted: it is stronger than both red and blue. */
  const colour = () =>
    browser.evaluate(() => {
      const submit = [...document.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Submit review"));
      const canvas = document.createElement("canvas").getContext("2d");
      if (!submit || !canvas) return "none";
      canvas.fillStyle = getComputedStyle(submit).backgroundColor;
      canvas.fillRect(0, 0, 1, 1);
      const [red, green, blue] = canvas.getImageData(0, 0, 1, 1).data;
      return green > red && green > blue ? "green" : "not green";
    });
  await shop.open({ "total.ts": "total\n" }, { "total.ts": "total in cents\n" });
  await expect(button).toBeVisible();
  await expect.poll(colour).toBe("green");

  const failing = shop.repo({ "total.ts": "total\n" }, { "total.ts": "total in euros\n" });
  github.failedChecks = ["Lint", "Page tests"];
  await shop.review(failing);
  await browser.keyboard.press("ControlOrMeta+Shift+Enter");
  await expect(screen.getByRole("dialog")).toContainText("2 checks failed");
  await expect.poll(colour).toBe("green");
});
