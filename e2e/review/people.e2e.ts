import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, fileRow, lines, test } from "../test.ts";

test("a file's owners show in its header, and People suggests reviewers and says who wrote the lines", async ({
  shop,
  github,
  page,
}) => {
  const price = (second: string) => lines(6, (n) => (n === 2 ? second : `line ${n}`));
  const repo = shop.repo({ CODEOWNERS: "/src/ @acme/shop\n", "src/price.ts": price("line 2") }, { "notes.md": "n\n" });
  // Bea rewrote line 2 on main before the branch was made on it; the review (Ann's) changes it again.
  repo.git("checkout", "-q", "main");
  writeFileSync(join(repo.dir, "src/price.ts"), price("bea's line"));
  repo.git("commit", "-q", "-am", "Price", "--author", "Bea <bea@example.com>");
  repo.git("update-ref", "refs/remotes/origin/main", "HEAD");
  repo.git("checkout", "-q", "feat");
  repo.git("rebase", "-q", "main");
  repo.commit({ "src/price.ts": price("ann's line") }, "Price again");
  github.reset(repo.git("rev-parse", "HEAD"), repo.git("rev-parse", "main"));
  await shop.review(repo);

  await fileRow(page, "price.ts").click();
  const owners = page.getByRole("button", { name: "Owners: @acme/shop" });
  await expect(owners).toBeVisible();
  await owners.click();
  await expect(page.getByRole("tab", { name: "People" })).toHaveAttribute("aria-selected", "true");

  // The owner first, then who changed the file lately; Ann, the change's author, is left out.
  const suggested = page.getByRole("list", { name: "Suggested reviewers" });
  await expect(suggested.getByRole("listitem")).toHaveCount(2);
  await expect(suggested.getByRole("listitem").first()).toContainText("@acme/shop");
  await expect(suggested.getByRole("listitem").first()).toContainText("owns /src/");
  await expect(suggested.getByRole("listitem").nth(1)).toContainText("Bea");
  await expect(suggested.getByRole("listitem").nth(1)).toContainText("changed 1 of these files lately");

  // Of this file: who last changed each line the diff shows, on both sides. Ann, the change's
  // author, wrote the four unchanged lines and the new line 2; Bea wrote the line 2 it replaces.
  const file = page.getByRole("list", { name: "Who wrote these lines" });
  await expect(file.getByRole("listitem").first()).toContainText("Ann");
  await expect(file.getByRole("listitem").first()).toContainText("Author");
  await expect(file.getByRole("listitem").first()).toContainText("5 lines of 6 here");
  await expect(file.getByRole("listitem").nth(1)).toContainText("Bea");
  await expect(file.getByRole("listitem").nth(1)).toContainText("1 line of 6 here");
  await expect(page.getByRole("region", { name: "People" })).toContainText("by /src/");

  // Picking people: their @-names (else their names) are copied together, and Esc lets them go.
  const bea = file.getByRole("button", { name: "Bea", exact: true });
  await bea.click();
  await expect(bea).toHaveAttribute("aria-pressed", "true");
  await suggested.getByRole("button", { name: "@acme/shop", exact: true }).click();
  await expect(page.getByText("2 people picked")).toBeVisible();
  await page.getByRole("button", { name: "Copy @-names" }).click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("Bea @acme/shop");
  await page.keyboard.press("Escape");
  await expect(bea).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByText("2 people picked")).toBeHidden();

  // A suggestion opens to the files that make it one, and a file opens in the review.
  await fileRow(page, "notes.md").click();
  await suggested.getByRole("button", { name: "Show Bea's files" }).click();
  const files = page.getByRole("list", { name: "Bea's files" });
  await expect(files).toContainText("price.ts");
  await expect(files).toContainText(/changed (just now|.* ago)/);
  await files.getByRole("button", { name: /price\.ts/ }).click();
  await expect(page.getByRole("navigation", { name: "File path" })).toContainText("price.ts");

  // A file no rule owns has no owners in its header, and the tab says why.
  await fileRow(page, "notes.md").click();
  await expect(page.getByRole("button", { name: /^Owners:/ })).toBeHidden();
  await expect(page.getByRole("region", { name: "People" })).toContainText("No rule in CODEOWNERS matches this file.");
});
