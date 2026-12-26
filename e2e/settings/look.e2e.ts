import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "../test.ts";

/** An editor's extension with one theme, as VS Code keeps it. */
function installTheme(home: string) {
  const extension = join(home, ".vscode/extensions/acme.dusk-1.0.0");
  mkdirSync(extension, { recursive: true });
  const manifest = { contributes: { themes: [{ label: "Acme Dusk", uiTheme: "vs-dark", path: "./dusk.json" }] } };
  writeFileSync(join(extension, "package.json"), JSON.stringify(manifest));
  writeFileSync(
    join(extension, "dusk.json"),
    `{
      // As an editor's theme is written: with comments, and a comma too many.
      "colors": { "editor.background": "#102030", "editor.foreground": "#f0f0f0" },
      "tokenColors": [{ "scope": "keyword", "settings": { "foreground": "#ff00aa" } },],
    }`,
  );
}

test("a theme your editor has installed is picked by its name, and colours the page and the code from the first frame", async ({
  nit,
  shop,
  app,
  screen,
  browser,
}) => {
  installTheme(nit.home);
  const repo = await shop.open({ "a.ts": "const a = 1;\n" }, { "a.ts": "const a = 2;\n" });
  await app.open(`${nit.url}/settings?page=appearance`);
  await screen.getByRole("button", { name: "Dark", exact: true }).click();
  await screen.getByRole("combobox", { name: "dark theme" }).click();
  await screen.getByRole("option", { name: "Acme Dusk" }).click();
  const page = () => browser.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--page"));
  await expect.poll(page).toBe("#102030");

  await shop.review(repo);
  expect(await page()).toBe("#102030");
  const keyword = () =>
    browser.evaluate(() => {
      const root = document.querySelector("[data-diff-scroll] diffs-container")?.shadowRoot;
      const word = [...(root?.querySelectorAll("[data-line] span") ?? [])].find((el) => el.textContent === "const");
      return word ? getComputedStyle(word).color : "none";
    });
  await expect.poll(keyword).not.toBe("none");
});

test("colour vision and reduced motion are on the page at once, and still after a reload", async ({
  nit,
  shop,
  app,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "a\n" }, { "a.ts": "b\n" });
  await app.open(`${nit.url}/settings?page=appearance`);
  const look = () =>
    browser.evaluate(() => {
      const { vision, motion } = document.documentElement.dataset;
      return `${vision} ${motion}`;
    });
  await screen.getByRole("combobox", { name: "Colour vision" }).click();
  await screen.getByRole("option", { name: "Red–green" }).click();
  await screen.getByRole("switch", { name: "Reduce motion" }).click();
  await expect.poll(look).toBe("red-green less");
  await browser.reload();
  await expect.poll(look).toBe("red-green less");
});
