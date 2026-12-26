import { chmodSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Nit } from "../nit.ts";
import { expect, test } from "../test.ts";

/** One result of a stand-in Trivy's SARIF, tagged with its severity as Trivy tags its rules. */
type Result = { rule: string; title: string; severity: string; path: string; line: number; end?: number };

/**
 * A stand-in `trivy` first on nit's PATH for one test: it prints these results as Trivy's SARIF and
 * counts its runs. Each test puts its own and takes it away, as one nit serves them all.
 */
function fakeTrivy(nit: Nit, results: Result[], fail?: string) {
  const program = join(nit.binDir, "trivy");
  const runs = join(nit.home, "trivy-runs");
  const sarif = JSON.stringify({
    runs: [
      {
        tool: {
          driver: {
            rules: results.map((r) => ({
              id: r.rule,
              shortDescription: { text: r.title },
              properties: { tags: ["security", r.severity] },
            })),
          },
        },
        results: results.map((r, i) => ({
          ruleId: r.rule,
          ruleIndex: i,
          locations: [
            {
              physicalLocation: {
                artifactLocation: { uri: r.path },
                region: { startLine: r.line, endLine: r.end ?? r.line },
              },
            },
          ],
        })),
      },
    ],
  });
  writeFileSync(join(nit.home, "trivy.sarif"), sarif);
  const answer = fail ? `echo "${fail}" >&2; exit 2` : `cat "${join(nit.home, "trivy.sarif")}"`;
  writeFileSync(program, `#!/bin/sh\necho run >> "${runs}"\n${answer}\n`);
  chmodSync(program, 0o755);
  return {
    runs: () => (existsSync(runs) ? readFileSync(runs, "utf8").trim().split("\n").length : 0),
    remove: () => {
      rmSync(program, { force: true });
      rmSync(runs, { force: true });
    },
  };
}

test("Trivy's findings show in the status bar, worst first, and under the lines they're on", async ({
  nit,
  shop,
  screen,
}) => {
  const trivy = fakeTrivy(nit, [
    { rule: "DS-0026", title: "No HEALTHCHECK defined", severity: "LOW", path: "Dockerfile", line: 1 },
    { rule: "aws-access-key-id", title: "AWS Access Key ID", severity: "CRITICAL", path: "config.env", line: 2 },
    { rule: "CVE-2021-23337", title: "lodash: command injection", severity: "HIGH", path: "untouched.json", line: 3 },
  ]);
  try {
    await shop.open(
      { "config.env": "A=1\n", Dockerfile: "FROM node\n", "untouched.json": "{}\n" },
      { "config.env": "A=1\nKEY=AKIA\n", Dockerfile: "FROM node:22\n", "untouched.json": "{}\n" },
    );
    const item = screen.getByRole("button", { name: "Trivy: 2 findings" });
    await item.click();
    const list = screen.getByRole("dialog", { name: "2 findings: 1 critical, 1 low" });
    await expect(list.getByText("1 more in files this change leaves alone")).toBeVisible();
    const rows = list.getByRole("button", { name: /config\.env:2|Dockerfile:1/ });
    await expect(rows.first()).toContainText("AWS Access Key ID");
    await expect(rows.nth(1)).toContainText("No HEALTHCHECK defined");

    await rows.first().click();
    await expect(list).toBeHidden();
    const note = screen.getByRole("button", { name: /Trivy.*Critical · AWS Access Key ID/ });
    await note.click();
    await expect(screen.getByText("aws-access-key-id")).toBeVisible();
    expect(trivy.runs()).toBe(1);
  } finally {
    trivy.remove();
  }
});

test("Scan with Trivy scans the same change again, and a scan that fails says why", async ({
  nit,
  shop,
  screen,
  browser,
}) => {
  const trivy = fakeTrivy(nit, [{ rule: "S1", title: "A secret", severity: "HIGH", path: "a.ts", line: 1 }]);
  try {
    await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
    await expect(screen.getByRole("button", { name: "Trivy: 1 finding" })).toBeVisible();

    const broken = fakeTrivy(nit, [], "FATAL unable to initialize the vulnerability database");
    await browser.keyboard.press("ControlOrMeta+k");
    await browser.keyboard.type("Scan with Trivy");
    await browser.keyboard.press("Enter");
    const failed = screen.getByRole("dialog", { name: "Trivy failed" });
    await expect(
      failed.getByText("Trivy stopped with code 2: FATAL unable to initialize the vulnerability database"),
    ).toBeVisible();
    expect(broken.runs()).toBe(2);

    fakeTrivy(nit, [{ rule: "S1", title: "A secret", severity: "HIGH", path: "a.ts", line: 1 }]);
    await failed.getByRole("button", { name: "Scan again" }).click();
    await expect(screen.getByRole("dialog", { name: "1 finding: 1 high" })).toBeVisible();
  } finally {
    trivy.remove();
  }
});

test("without Trivy nothing shows until you ask for a scan, then the way to install it", async ({
  shop,
  screen,
  browser,
}) => {
  await shop.open({ "a.ts": "one\n" }, { "a.ts": "two\n" });
  await expect(screen.getByText("two")).toBeVisible();
  await expect(screen.getByRole("button", { name: /^Trivy/ })).toBeHidden();

  await browser.keyboard.press("ControlOrMeta+k");
  await browser.keyboard.type("Scan with Trivy");
  await browser.keyboard.press("Enter");
  const missing = screen.getByRole("dialog", { name: "Trivy isn't installed" });
  await expect(missing.getByRole("link", { name: "Install Trivy" })).toHaveAttribute(
    "href",
    "https://trivy.dev/latest/getting-started/installation/",
  );
  await browser.keyboard.press("Escape");
  await expect(screen.getByRole("button", { name: /^Trivy/ })).toBeHidden();
});
