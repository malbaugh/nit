import { expect, spyOn, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { noop } from "../lib/lifecycle";
import { api } from "./api";
import { queryClient, ratingNow, ratingQuery, warmCommits } from "./query";

test("a rating that failed isn't kept as an answer: the next ask goes out again", async () => {
  const said = spyOn(console, "warn").mockImplementation(noop);
  const ask = spyOn(api, "rating").mockRejectedValueOnce(new Error("nit is restarting"));
  await queryClient.query(ratingQuery("r1", "")).catch(noop);
  expect(ratingNow({ rev: "r1", drafts: [] })).toBeUndefined();
  expect(said).toHaveBeenCalledTimes(1);

  const rating = { level: "low", total: 3, risks: [] } as unknown as Awaited<ReturnType<typeof api.rating>>;
  ask.mockResolvedValueOnce(rating);
  await queryClient.query(ratingQuery("r1", "")).catch(noop);
  expect(ratingNow({ rev: "r1", drafts: [] })).toEqual(rating);
  said.mockRestore();
  ask.mockRestore();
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
