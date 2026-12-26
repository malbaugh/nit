import { expect, test } from "../test.ts";

/** A package-lock.json pinning these packages, one line per field as npm writes it. */
const lock = (packages: Record<string, string>) =>
  `${JSON.stringify(
    {
      name: "app",
      lockfileVersion: 3,
      packages: {
        "": { name: "app" },
        ...Object.fromEntries(Object.entries(packages).map(([name, version]) => [`node_modules/${name}`, { version }])),
      },
    },
    null,
    2,
  )}\n`;

test("a lockfile shows the packages its change moves, and its lines when asked", async ({ shop, screen, browser }) => {
  await shop.open(
    { "package-lock.json": lock({ lodash: "4.17.20", "left-pad": "1.3.0", react: "18.2.0" }), "a.ts": "a\n" },
    { "package-lock.json": lock({ lodash: "4.17.21", react: "18.2.0", zod: "3.23.0", "@types/node": "22.0.0" }) },
  );

  // Opened by itself: a lockfile is generated, so the list sets it aside until generated files are shown.
  const packages = screen.getByRole("region", { name: "Packages in package-lock.json" });
  await expect(packages.getByRole("heading", { level: 2 })).toHaveText("1 updated · 2 added · 1 removed");
  await expect(packages).toContainText("1 unchanged");
  await expect(packages.getByRole("region", { name: "Updated" })).toContainText(/lodash\s*4\.17\.20\s*4\.17\.21/);
  await expect(packages.getByRole("region", { name: "Added" })).toContainText("@types/node");
  await expect(packages.getByRole("region", { name: "Removed" })).toContainText("left-pad");
  // Its row, once generated files are shown, counts packages, not the lockfile's lines.
  await screen.getByRole("button", { name: /^Hide files/ }).click();
  await screen.getByRole("menuitemcheckbox", { name: /generated/i }).click();
  await browser.keyboard.press("Escape");
  await expect(screen.getByRole("treeitem", { name: /package-lock\.json/ })).toContainText("+2 ~1 −1");

  await packages.getByRole("button", { name: "Show the lines" }).click();
  await expect(packages).toBeHidden();
  await expect(screen.getByRole("group", { name: "Diff layout" })).toBeVisible();
});
