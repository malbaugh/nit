# Browser tests

These drive nit's page in Chromium the way a person does: clicks, keys, drags and what is on the screen. They run on Bun with [Flashwright](https://flashwright.dev), a faster build of Playwright: its API and its docs are Playwright's.

```sh
mise e2e                    # every test
mise e2e -- review/         # one folder
mise e2e -- review/copy.e2e.ts
```

The task builds the page and a debug nit first; the first run downloads Chromium. On your machine a run leaves its browser ready for the next one for five minutes: `FLASHWRIGHT_SESSION=0` turns that off.

| File | What it holds |
| --- | --- |
| `review/`, `launchpad/`, `settings/` | The tests, by part of the page |
| `test.ts` | `test` with `shop` (a repository and its review), `github` and `nit`, and helpers that find lines of the diff |
| `nit.ts` | A debug nit of the worker's own (its own port, data, settings and keychain), and the test repositories |
| `github.ts` | The GitHub that nit talks to: pull request #7, its threads, the pull requests waiting for you, and what nit posted |
| `test-results/` | What a run leaves: a trace of each failed test, for `bunx --bun playwright show-trace` (ignored) |

Nothing reaches your nit, your keychain, your GitHub account or your git config. A debug build reads `NIT_TEST_GITHUB` for the stand-in's address; a release build never does.

```ts
test("a folder you closed stays closed when a commit adds a file to it", async ({ shop, page }) => {
  const repo = await shop.open({ "src/a.ts": "a\n" }, { "src/a.ts": "b\n", "src/b.ts": "c\n" });
  await page.getByRole("treeitem", { name: "src" }).click();
  repo.commit({ "src/c.ts": "d\n" }, "Another file");
  await shop.refresh();
  await expect(page.getByRole("treeitem", { name: "src" })).toHaveAttribute("aria-expanded", "false");
});
```

Each test gets a repository of its own (`main`, and `feat` checked out on top of it), named so nothing it marks or drafts carries into another test, and starts from the same settings and layout, whatever the test before it changed. A commit in a test shows the page's "Out of date" bar, as it does for you: `shop.refresh()` clicks its Refresh. GitHub's state is the test's to set before it opens the review (`github.threads`, `github.waiting`, `github.down`); what nit posts lands in `github.threads`.
