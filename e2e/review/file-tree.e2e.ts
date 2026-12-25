import { expect, test } from "../test.ts";

test("a folder you closed stays closed when a commit adds a file to it", async ({ shop, screen }) => {
  const repo = await shop.open(
    { "src/money/total.ts": "a\n", "README.md": "hi\n" },
    { "src/money/total.ts": "a\nb\n", "src/money/tax.ts": "c\n", "README.md": "hi there\n" },
  );
  const folder = screen.getByRole("treeitem", { name: "src / money" });
  await folder.click();
  await expect(folder).toHaveAttribute("aria-expanded", "false");

  repo.commit({ "src/money/fees.ts": "d\n" }, "Fees");
  await shop.refresh();

  await expect(screen.getByText("0 of 4 viewed")).toBeVisible();
  await expect(folder).toHaveAttribute("aria-expanded", "false");
  await expect(screen.getByRole("treeitem", { name: "fees.ts" })).toBeHidden();
});

test("a file clicked while the list is still scrolling opens", async ({ shop, browser, screen }) => {
  const many = Object.fromEntries(
    Array.from({ length: 80 }, (_, i) => [`file-${String(i).padStart(2, "0")}.ts`, "a\n"]),
  );
  await shop.open({ "read.me": "a\n" }, many);
  const list = (await screen.getByRole("treeitem", { name: "file-05.ts" }).boundingBox())!;

  await browser.mouse.move(list.x + 40, list.y + list.height / 2);
  // The list has moved and come to rest, and still counts as scrolling for a moment.
  const stillScrolling = () =>
    browser.evaluate(async () => {
      const tree = [...document.querySelectorAll("*")].find((e) =>
        e.shadowRoot?.querySelector("[data-file-tree-virtualized-scroll]"),
      )!.shadowRoot!;
      const list = tree.querySelector("[data-file-tree-virtualized-scroll]")!;
      let before = 0;
      while (list.scrollTop === 0 || list.scrollTop !== before) {
        before = list.scrollTop;
        await new Promise(requestAnimationFrame);
      }
      return !!tree.querySelector("[data-is-scrolling]");
    });
  // On a busy machine the moment can be over before it is read: the list is scrolled again.
  let scrolling = false;
  for (let turn = 0; turn < 8 && !scrolling; turn++) {
    await browser.mouse.wheel(0, turn % 2 ? -200 : 400);
    scrolling = await stillScrolling();
  }
  expect(scrolling).toBe(true);
  await browser.mouse.down();
  await browser.mouse.up();

  // The row that scrolled under the pointer is the file on screen.
  const path = screen.getByRole("navigation", { name: "File path" });
  await expect(path).not.toHaveText("file-00.ts");
  await expect(path).not.toHaveText("file-05.ts");
});

test("folding a folder leaves the open file marked, and turns no arrow but its own", async ({
  shop,
  browser,
  screen,
}) => {
  await shop.open(
    { "a/one.ts": "a\n", "b/two.ts": "a\n", "c/three.ts": "a\n", "c/four.ts": "a\n" },
    { "a/one.ts": "b\n", "b/two.ts": "b\n", "c/three.ts": "b\n", "c/four.ts": "b\n" },
  );
  const open = screen.getByRole("treeitem", { name: "three.ts" });
  await open.click();
  await expect(open).toHaveAttribute("aria-selected", "true");
  await browser.evaluate(() => {
    const seen: string[] = [];
    (window as { turned?: string[] }).turned = seen;
    for (const e of document.querySelectorAll("*"))
      e.shadowRoot?.addEventListener(
        "transitionrun",
        (event) => {
          const { propertyName, target } = event as TransitionEvent;
          if (propertyName === "transform")
            seen.push((target as Element).closest<HTMLElement>("[data-item-path]")?.dataset.itemPath ?? "");
        },
        true,
      );
    return true;
  });

  const folder = screen.getByRole("treeitem", { name: "a", exact: true });
  await folder.click();

  await expect(folder).toHaveAttribute("aria-expanded", "false");
  await expect(folder).toHaveAttribute("aria-selected", "false");
  await expect(open).toHaveAttribute("aria-selected", "true");
  expect(await browser.evaluate(() => (window as { turned?: string[] }).turned ?? [])).toEqual(["a/"]);
});
