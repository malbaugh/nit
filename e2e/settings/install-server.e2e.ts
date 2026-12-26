import { chmodSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "../test.ts";

test("a language server that isn't installed shows its command, installs and is turned on, or says why it didn't", async ({
  shop,
  nit,
  app,
  screen,
  browser,
}) => {
  const program = (name: string, script: string) => {
    writeFileSync(join(nit.binDir, name), `#!/bin/sh\n${script}\n`);
    chmodSync(join(nit.binDir, name), 0o755);
  };
  await shop.open({ "a.zig": "const a = 1;\n" }, { "a.zig": "const a = 2;\n" });
  try {
    program("brew", 'echo "Error: No internet" >&2\nexit 1');
    await app.open(`${nit.url}/settings?page=languages`);
    const install = screen.getByRole("button", { name: "Install the Zig server" });
    await install.click();
    await expect(screen.getByText("brew install zls")).toBeVisible();
    await screen.getByRole("button", { name: "Cancel" }).click();
    await expect(screen.getByText("brew install zls")).toBeHidden();

    await install.click();
    await screen.getByRole("button", { name: "Run it" }).click();
    // Under its row, where it stays: no toast says it again.
    await expect(screen.getByRole("alert").filter({ hasText: "No internet" })).toBeVisible();
    await expect(browser.locator(".toast")).toHaveCount(0);

    // Homebrew's part: the arguments it was given, and the program it leaves on PATH.
    const zls = join(nit.binDir, "zls");
    program(
      "brew",
      `[ "$*" = "install zls" ] || exit 1\nprintf '#!/bin/sh\\necho 0.15.0\\n' > '${zls}'\nchmod 755 '${zls}'`,
    );
    await screen.getByRole("button", { name: "Try again" }).click();
    await expect(screen.getByRole("switch", { name: /^Zig server for this repository/ })).toBeChecked();
    await expect(screen.getByText("No internet")).toBeHidden();
    await expect(install).toBeHidden();
  } finally {
    // The nit is shared by the worker's tests.
    for (const name of ["brew", "zls"]) rmSync(join(nit.binDir, name), { force: true });
  }
});
