import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, fileRow, lines, test } from "../test.ts";

test("a file's owners show in its header, and People suggests reviewers and says who wrote the lines", async ({
  shop,
  github,
  screen,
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

  await fileRow(screen, "price.ts").click();
  const owners = screen.getByRole("button", { name: "Owners: @acme/shop" });
  await expect(owners).toBeVisible();
  await owners.click();
  await expect(screen.getByRole("tab", { name: "People" })).toHaveAttribute("aria-selected", "true");

  // The owner first, then who changed the file lately; Ann, the change's author, is left out.
  const suggested = screen.getByRole("list", { name: "Suggested reviewers" });
  await expect(suggested.getByRole("listitem")).toHaveCount(2);
  await expect(suggested.getByRole("listitem").first()).toContainText("@acme/shop");
  await expect(suggested.getByRole("listitem").first()).toContainText("owns /src/");
  await expect(suggested.getByRole("listitem").nth(1)).toContainText("Bea");
  await expect(suggested.getByRole("listitem").nth(1)).toContainText("changed 1 of these files lately");

  // Of this file: who wrote the line the review changes, then Ann, marked as its author.
  const file = screen.getByRole("list", { name: "Who knows this file" });
  await expect(file.getByRole("listitem").first()).toContainText("Bea");
  await expect(file.getByRole("listitem").first()).toContainText("wrote most of these lines");
  await expect(file.getByRole("listitem").nth(1)).toContainText("Ann");
  await expect(file.getByRole("listitem").nth(1)).toContainText("Author");
  await expect(screen.getByRole("region", { name: "People" })).toContainText("by /src/");

  // A file no rule owns has no owners in its header, and the tab says why.
  await fileRow(screen, "notes.md").click();
  await expect(screen.getByRole("button", { name: /^Owners:/ })).toBeHidden();
  await expect(screen.getByRole("region", { name: "People" })).toContainText(
    "No rule in CODEOWNERS matches this file.",
  );
});
