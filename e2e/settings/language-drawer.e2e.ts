import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "../test.ts";

test("a language's drawer adds a server of yours, chooses it, goes back to nit's choice and removes it", async ({
  shop,
  nit,
  page,
}) => {
  const config = join(nit.configDir, "config.toml");
  const before = readFileSync(config, "utf8");
  const written = () => readFileSync(config, "utf8");
  await shop.open({ "a.ts": "const a = 1;\n" }, { "a.ts": "const a = 2;\n" });
  try {
    await page.goto(`${nit.url}/settings?page=language-servers`);
    await page.getByRole("button", { name: "TypeScript, JavaScript settings" }).click();
    const drawer = page.getByRole("dialog", { name: "TypeScript, JavaScript" });
    await expect(drawer).toBeVisible();
    await expect(page.getByRole("radio", { name: "nit's choice" })).toBeChecked();

    await page.getByRole("button", { name: "Add your own…" }).click();
    const form = page.getByRole("form", { name: "Add your own server" });
    // A name nit has for its own: said before it is saved, and Save waits.
    await form.getByLabel("Name").fill("vtsls");
    await form.getByLabel("Command").fill("tsrs --lsp");
    await expect(form.getByRole("alert")).toContainText('nit has its own "vtsls"');
    await expect(form.getByLabel("Language id for .tsx")).toHaveValue("typescriptreact");
    await form.getByLabel("Name").fill("tsrs");
    await expect(form.getByRole("alert")).toBeEmpty();
    await form.getByRole("button", { name: "Save" }).click();

    // Saved and chosen: it answers for TypeScript from now on, once it is on here.
    const tsrs = page.getByRole("radio", { name: "tsrs" });
    await expect(tsrs).toBeChecked();
    await expect.poll(written).toContain('[language-servers.tsrs]\ncommand = ["tsrs", "--lsp"]');
    await expect.poll(written).toContain('[languages.typescript]\nserver = "tsrs"');

    await page.getByRole("button", { name: "Back to nit's choice" }).click();
    await expect(page.getByRole("radio", { name: "nit's choice" })).toBeChecked();
    await expect.poll(written).not.toContain("[languages.typescript]");
    // The radio is drawn by its label: a click there chooses it.
    await page.locator("label").filter({ has: tsrs }).click();
    await expect(tsrs).toBeChecked();
    await expect.poll(written).toContain('server = "tsrs"');

    // Removed, it goes from every place that named it: nit's choice answers again.
    const remove = page.getByRole("button", { name: "Remove", exact: true });
    await remove.click();
    await page.getByRole("button", { name: "Remove tsrs?" }).click();
    await expect(tsrs).toBeHidden();
    await expect(page.getByRole("radio", { name: "nit's choice" })).toBeChecked();
    await expect.poll(written).not.toContain("tsrs");

    // Closed, the list is where it was beneath it.
    await drawer.getByRole("button", { name: "Close" }).click();
    await expect(drawer).toBeHidden();
    await expect(page.getByRole("heading", { level: 2, name: "Language servers" })).toBeVisible();
  } finally {
    // The nit is shared by the worker's tests.
    writeFileSync(config, before);
  }
});

test("a server for a language nit has none for is added from the foot of the page, and is a language of its own", async ({
  shop,
  nit,
  page,
}) => {
  const config = join(nit.configDir, "config.toml");
  const before = readFileSync(config, "utf8");
  const written = () => readFileSync(config, "utf8");
  await shop.open({ "a.ts": "const a = 1;\n" }, { "a.ts": "const a = 2;\n" });
  try {
    await page.goto(`${nit.url}/settings?page=language-servers`);
    await page.getByRole("button", { name: "Add a server for another language" }).click();
    const drawer = page.getByRole("dialog", { name: "Add a server" });
    const form = drawer.getByRole("form", { name: "Add your own server" });
    await form.getByLabel("Name").fill("nil");
    await form.getByLabel("Command").fill("nil");
    await form.getByLabel("Extension 1", { exact: true }).fill("nix");
    await form.getByLabel("Language id for .nix").fill("nix");
    await form.getByRole("button", { name: "Save" }).click();

    await expect(drawer).toBeHidden();
    await expect.poll(written).toContain('[language-servers.nil]\ncommand = ["nil"]');
    await expect(page.getByRole("button", { name: "nil settings" })).toBeVisible();
  } finally {
    // The nit is shared by the worker's tests.
    writeFileSync(config, before);
  }
});
