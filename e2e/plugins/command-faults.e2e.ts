import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Nit } from "../nit.ts";
import { expect, test } from "../test.ts";

/** A plugin in nit's plugins folder for one test: each test names its own, as one nit serves them all. */
function plugin(nit: Nit, name: string, commands: string) {
  const dir = join(nit.configDir, "plugins", name);
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "plugin.lua"),
    `return nit.plugin({\n\tname = "${name}",\n\tversion = "1.0.0",\n\tcommands = {\n${commands}\n\t},\n})\n`,
  );
  return { remove: () => rmSync(dir, { recursive: true, force: true }) };
}

test("a command that can't reach its service says so in the status bar until it's dismissed", async ({
  nit,
  shop,
  screen,
  browser,
}) => {
  const tracker = plugin(
    nit,
    "tracker",
    `{ id = "tracker.sync", title = "Sync issues", keys = "g y", run = function()
		error(nit.error("offline", "The issue tracker didn't answer"))
	end },`,
  );
  try {
    await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
    await expect(screen.getByText("two")).toBeVisible();
    await browser.keyboard.press("g");
    await browser.keyboard.press("y");

    const fault = screen.getByRole("button", { name: "Sync issues" });
    await fault.click();
    const popup = screen.getByRole("dialog", { name: "Can't reach Tracker" });
    await expect(popup.getByText("The issue tracker didn't answer")).toBeVisible();

    await popup.getByRole("button", { name: "Try again" }).click();
    await expect(fault).toBeVisible();

    await fault.click();
    await screen.getByRole("dialog", { name: "Can't reach Tracker" }).getByRole("button", { name: "Dismiss" }).click();
    await expect(fault).toBeHidden();
  } finally {
    tracker.remove();
  }
});

test("a command that crashes offers its log, and three crashes turn its plugin off until it's turned back on", async ({
  nit,
  shop,
  screen,
  browser,
}) => {
  const crashy = plugin(
    nit,
    "crashy",
    `{ id = "crashy.go", title = "Go", run = function() local t = nil; return t.field end },`,
  );
  const runFromPalette = async () => {
    await browser.keyboard.press("ControlOrMeta+k");
    await browser.keyboard.type("Crashy: Go");
    await browser.keyboard.press("Enter");
  };
  try {
    await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
    await runFromPalette();
    const fault = screen.getByRole("button", { name: "Go" });
    await fault.click();
    const failed = screen.getByRole("dialog", { name: "Go failed" });
    await expect(failed.getByText(/^crashy\/plugin\.lua:\d+: attempt to index nil with 'field'$/)).toBeVisible();
    await failed.getByRole("button", { name: "Show the log" }).click();
    await expect(failed.getByText(/error crashy\.go crashy\/plugin\.lua:\d+: attempt to index nil/)).toBeVisible();
    await browser.keyboard.press("Escape");

    await runFromPalette();
    await runFromPalette();
    await fault.click();
    const stopped = screen.getByRole("dialog", { name: "Crashy stopped" });
    await expect(stopped.getByText("Crashy failed 3 times in a minute, so nit turned it off.")).toBeVisible();
    await stopped.getByRole("button", { name: "Turn back on" }).click();
    await expect(fault).toBeHidden();

    await runFromPalette();
    await fault.click();
    await expect(screen.getByRole("dialog", { name: "Go failed" })).toBeVisible();
  } finally {
    crashy.remove();
  }
});

test("nit --debug prints a run's lines, its effects and the page's span for it under one trace", async ({
  nit,
  shop,
  browser,
}) => {
  const traced = plugin(
    nit,
    "traced",
    `{ id = "traced.open", title = "Open the issue", run = function(ctx)
		ctx:progress(nil, "Finding the issue")
		ctx:open_url("https://example.com/issue/7")
	end },`,
  );
  await nit.debug(true);
  try {
    await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
    await browser.keyboard.press("ControlOrMeta+k");
    await browser.keyboard.type("Traced: Open the issue");
    await browser.keyboard.press("Enter");

    await expect.poll(() => nit.log()).toContain("span Plugins.run");
    const log = nit.log();
    const opened = log.match(
      /plugin traced info · traced\.open · run (\S+) · trace ([0-9a-f]{32}) · opened https:\/\/example\.com\/issue\/7/,
    );
    const span = log.match(/span Plugins\.run · \d+ ms · ok · trace ([0-9a-f]{32}) .*plugin\.run=(\S+)/);
    expect(opened, log).not.toBeNull();
    expect(span, log).not.toBeNull();
    const [, run, trace] = opened ?? [];
    expect([span?.[1], span?.[2]]).toEqual([trace, run]);
    expect(log).toContain(
      `plugin traced info · traced.open · run ${run} · trace ${trace} · progress: Finding the issue`,
    );
  } finally {
    await nit.debug(false);
    traced.remove();
  }
});
