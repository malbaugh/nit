import { expect, spyOn, test } from "bun:test";
import { noop } from "~/shared/lib/lifecycle";
import { api } from "~/shared/server/api";
import { queryClient, ratingQuery } from "~/shared/server/query";
import { ratingNow } from "./rated";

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
