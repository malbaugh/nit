import { expect, test } from "bun:test";
import type { Bases, GitHubState } from "~/shared/server/types";
import type { INotificationService } from "~/shared/services/notification-service";
import { Store } from "~/shared/state/service";
import type { State } from "~/shared/state/state";
import { BaseService, baseChoices, baseLabel, otherThanPullRequest, tabTitle } from "./base-service";

function setUp(
  o: { suggesting?: boolean; save?: () => Promise<string[]>; change?: () => Promise<{ id: string }> } = {},
) {
  const did: string[] = [];
  const store = new Store({
    suggesting: o.suggesting ? { draftId: "d" } : null,
    data: { base: "origin/main" },
  } as unknown as Pick<State, "suggesting" | "data">);
  const notifications = {
    info: (t: string) => void did.push(`info ${t}`),
    error: (t: string) => void did.push(`error ${t}`),
  } as unknown as INotificationService;
  const service = new BaseService(
    store,
    { changeBase: o.change ?? (async (base) => ({ id: `on-${base}` })) },
    {
      finishEditing: () => void did.push("finish"),
      readyToPost:
        o.save ??
        (async () => {
          did.push("save");
          return [];
        }),
    },
    { moveSummary: (id) => void did.push(`summary ${id}`) },
    notifications,
    (id) => void did.push(`open ${id}`),
  );
  return { service, did };
}

test("what you were writing is saved and goes along before the other review opens", async () => {
  const { service, did } = setUp();
  await service.changeBase("HEAD");
  expect(did).toEqual(["finish", "save", "summary on-HEAD", "open on-HEAD"]);
});

test("the base it already has changes nothing", async () => {
  const { service, did } = setUp();
  await service.changeBase("origin/main");
  expect(did).toEqual([]);
});

test("you stay where you are when a comment can't be saved, the base isn't there, or a suggestion is open", async () => {
  const unsaved = setUp({ save: () => Promise.reject(new Error("x")) });
  await unsaved.service.changeBase("HEAD");
  expect(unsaved.did.at(-1)).toContain("couldn't save your comments");
  const missing = setUp({ change: () => Promise.reject(new Error("There's no branch or commit called x")) });
  await missing.service.changeBase("x");
  expect(missing.did.at(-1)).toBe("error There's no branch or commit called x");
  const suggesting = setUp({ suggesting: true });
  await suggesting.service.changeBase("HEAD");
  expect(suggesting.did).toEqual(["info Finish the suggestion first: ⌘↵ keeps it, Esc drops it."]);
  for (const { did } of [unsaved, missing, suggesting]) expect(did.some((d) => d.startsWith("open"))).toBe(false);
});

test("the base being changed to is said from the pick until the page leaves, and a second pick meanwhile is ignored", async () => {
  let answer = (_: { id: string }) => {};
  const { service, did } = setUp({
    change: () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  });
  let changes = 0;
  service.onDidChangeChanging(() => changes++);
  expect(service.changingTo).toBeNull();
  const first = service.changeBase("HEAD");
  expect(service.changingTo).toBe("HEAD");
  await service.changeBase("main");
  // The server is asked once what was being written is saved.
  await new Promise((resolve) => setTimeout(resolve, 0));
  answer({ id: "on-HEAD" });
  await first;
  expect(did.filter((d) => d.startsWith("open"))).toEqual(["open on-HEAD"]);
  expect(service.changingTo).toBe("HEAD");
  expect(changes).toBe(1);
});

test("a base that couldn't be changed to is no longer said, and can be picked again", async () => {
  const { service } = setUp({ change: () => Promise.reject(new Error("There's no branch or commit called x")) });
  await service.changeBase("x");
  expect(service.changingTo).toBeNull();
});

const bases: Bases = {
  base: "origin/release",
  pullRequest: null,
  default: "origin/main",
  used: ["origin/release", "HEAD", "origin/main"],
  branches: ["feature/a", "origin/release", "origin/main"].map((name) => ({
    name,
    subject: `Last on ${name}`,
    at: 1,
    merged: false,
  })),
};
const github = (base: string, mergeBase: string | null) =>
  ({ status: "ready", pr: { number: 7, base, mergeBase } }) as unknown as GitHubState;

test("each base is offered once, the likeliest first", () => {
  expect(baseChoices(bases, null).map((c) => [c.base, c.group])).toEqual([
    ["origin/main", "Suggested"],
    ["HEAD", "Suggested"],
    ["origin/release", "Compared before"],
    ["feature/a", "Branches"],
  ]);
});

test("a pull request's own base comes first, as GitHub names it or as the review was opened", () => {
  const first = (b: Bases, gh: GitHubState | null) => baseChoices(b, gh)[0];
  expect(first(bases, github("origin/next", "x"))).toEqual({
    base: "origin/next",
    group: "Suggested",
    note: "the pull request's base",
  });
  expect(first({ ...bases, pullRequest: "origin/v2" }, github("origin/next", "x")).base).toBe("origin/v2");
});

test("a review is on another base than its pull request by where the diffs start, not by name", () => {
  const on = (mergeBase: string, gh: GitHubState | null) =>
    otherThanPullRequest({ data: { base: "main", mergeBase }, github: gh } as unknown as State);
  expect(on("aaa", github("origin/main", "aaa"))).toBeNull();
  expect(on("bbb", github("origin/main", "aaa"))).toBe("origin/main");
  // Its base was never fetched here, or there is no pull request: nothing to say.
  expect(on("bbb", github("origin/main", null))).toBeNull();
  expect(on("bbb", null)).toBeNull();
});

test("a base is named for a reader", () => {
  expect(baseLabel("HEAD")).toBe("uncommitted changes");
  expect(baseLabel("0123456789012345678901234567890123456789")).toBe("0123456");
  expect(baseLabel("origin/main")).toBe("origin/main");
});

test("a tab is titled by its pull request, or by its branch and base", () => {
  const data = { repo: "/Users/me/code/shop-fix-tax", branch: "fix/tax", base: "origin/main" };
  expect(tabTitle(null, null)).toBe("nit");
  expect(tabTitle(data, null)).toBe("fix/tax → origin/main · shop-fix-tax");
  expect(tabTitle({ ...data, base: "HEAD" }, null)).toBe("fix/tax → uncommitted changes · shop-fix-tax");
  const pr = { number: 2139, title: "Send part files", url: "https://github.com/acme/shop/pull/2139" };
  expect(tabTitle(data, pr)).toBe("#2139 Send part files · shop");
});
