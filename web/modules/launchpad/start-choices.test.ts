import { expect, test } from "bun:test";
import type { WaitingPullRequest } from "~/shared/server/api";
import type { Bases, Commit } from "~/shared/server/types";
import { findChoices, startChoices } from "./start-choices";

const bases: Bases = {
  base: "main",
  pullRequest: null,
  default: "origin/main",
  used: [],
  branches: ["fix/tax", "origin/fix/tax", "origin/main", "origin/spike", "main"].map((name) => ({
    name,
    subject: `Last on ${name}`,
    at: 5,
    merged: name === "origin/main" || name === "main",
  })),
};
const commits = Array.from({ length: 9 }, (_, i) => ({
  sha: `${i}`.repeat(40),
  subject: i === 8 ? "Round the total" : `Step ${i}`,
  at: i,
  add: 1,
  del: 0,
})) as unknown as Commit[];
const waiting = [{ number: 12, title: "Refunds", updatedAt: "2026-12-25T00:00:00Z" }] as WaitingPullRequest[];
const all = startChoices(bases, commits, waiting);

test("a branch is listed once, and one with nothing to review not at all", () => {
  expect(all.filter((c) => c.group === "Branches").map((c) => c.name)).toEqual(["fix/tax", "origin/spike"]);
});

test("nothing typed lists the first few of every group", () => {
  const { list } = findChoices(all, " ");
  expect(list.map((c) => c.name)).toEqual([
    ...["fix/tax", "origin/spike"],
    ...["0000000", "1111111", "2222222", "3333333", "4444444"],
    "#12",
  ]);
});

test("typing finds past the first few, by name or by what it says", () => {
  const { list, marks } = findChoices(all, "Round");
  expect(list.map((c) => [c.group, c.name])).toEqual([
    ["Latest commits", "8888888"],
    ["As typed", "Round"],
  ]);
  expect(marks.get(`${list[0].target}|t`)?.toSorted((a, b) => a - b)).toEqual([0, 1, 2, 3, 4]);
});

test("what is typed is a choice of its own, unless a row is exactly it", () => {
  expect(findChoices(all, "v1.2.0").list.map((c) => c.target)).toEqual(["v1.2.0"]);
  const typed = (text: string) => findChoices(all, text).list.filter((c) => c.group === "As typed").length;
  expect([typed("fix/tax"), typed("12"), typed("#12"), typed("fix/ta")]).toEqual([0, 0, 0, 1]);
});
