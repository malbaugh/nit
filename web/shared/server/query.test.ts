import { expect, spyOn, test } from "bun:test";
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { api } from "./api";
import { boundFileText, FILE_TEXT_KEPT, hoverQuery, keptQuery, warmCommits } from "./query";

test("a hover with nothing but why the server said nothing is an answer, asked again next time; with neither, it is none", async () => {
  const at = { path: "a.mjs", side: "additions", line: 3 } as const;
  const why = "tsrs has nothing on `writeFileSync` (from `node:fs`).";
  const hover = spyOn(api, "hover").mockResolvedValue({ markdown: null, source: "lsp", packages: null, why });
  const client = new QueryClient();
  expect(await client.fetchQuery(hoverQuery("r1", at, 9))).toEqual({ markdown: "", packages: null, why });
  // Adding the file to a tsconfig changes nothing in the review: the next rest asks again.
  await client.fetchQuery(hoverQuery("r1", at, 9));
  expect(hover).toHaveBeenCalledTimes(2);

  hover.mockResolvedValue({ markdown: null, source: "lsp" });
  await expect(client.fetchQuery(hoverQuery("r1", at, 10))).rejects.toThrow("No answer yet");
  hover.mockRestore();
});

test("warming the commits page asks for the newest commit's patch only when it is small", async () => {
  const commit = (sha: string) => ({ sha }) as unknown as Awaited<ReturnType<typeof api.commits>>["commits"][number];
  const commits = spyOn(api, "commits").mockResolvedValue({ own: true, commits: [commit("small"), commit("old")] });
  const sizes = spyOn(api, "commitSizes").mockResolvedValue({
    small: { add: 10, del: 2, files: [] },
    big: { add: 600_000, del: 200_000, files: [] },
  });
  const patch = spyOn(api, "commitPatch").mockResolvedValue("diff --git a/a b/a\n");
  await warmCommits(new QueryClient(), "r1");
  expect(patch.mock.calls).toEqual([["small"]]);

  commits.mockResolvedValue({ own: true, commits: [commit("big")] });
  await warmCommits(new QueryClient(), "r2");
  expect(patch.mock.calls).toEqual([["small"]]);
  for (const spy of [commits, sizes, patch]) spy.mockRestore();
});

test("reading 13,000 files' text keeps no more than the bound, letting the oldest go and keeping the one on screen", () => {
  const client = new QueryClient();
  const bound = boundFileText(client);
  const side = "x".repeat(8_192);
  const key = (i: number) => ["file", "rev", `f${i}.ts`, ""];
  // The first file is on a screen the whole time.
  const stop = new QueryObserver(client, { queryKey: key(0), enabled: false }).subscribe(() => {});
  client.setQueryData(key(0), { old: side, new: side });
  for (let i = 1; i < 13_000; i++) client.setQueryData(key(i), { old: side, new: side });
  const kept = client.getQueryCache().findAll({ queryKey: ["file"] });
  expect(kept.length * 2 * side.length).toBeLessThanOrEqual(FILE_TEXT_KEPT);
  expect(client.getQueryData(key(12_999))).toBeDefined();
  expect(client.getQueryData(key(1))).toBeUndefined();
  expect(client.getQueryData(key(0))).toBeDefined();
  stop();
  bound();
});

test("what this browser keeps is read once a page, by whoever asks first, and a change is every reader's", async () => {
  const client = new QueryClient();
  const [routes, services] = await Promise.all([client.query(keptQuery), client.query(keptQuery)]);
  expect(routes).toBe(services);
  services.keep("nit.home", "{}");
  expect((await client.query(keptQuery)).read("nit.home")).toBe("{}");
  await client.invalidateQueries();
  expect(await client.query(keptQuery)).toBe(routes);
});
