import { expect, test } from "bun:test";
import { keptInMemory } from "../lib/storage";
import { keepSeen, type LastSeen, readSeen, takeOpened } from "./last-seen";

const HOUR = 60 * 60 * 1000;

const seen = (branch: string): LastSeen => ({
  branch,
  base: "main",
  files: 3,
  commits: 2,
  pending: 1,
  github: null,
  merge: null,
});

test("a review draws from what it last showed for a day, and never from another review's", () => {
  const storage = keptInMemory();
  keepSeen(storage, "/r/a/", seen("a"), 0);
  expect(readSeen(storage, "/r/a/", 23 * HOUR)?.branch).toBe("a");
  expect(readSeen(storage, "/r/a/", 25 * HOUR)).toBeNull();
  expect(readSeen(storage, "/r/b/", 0)).toBeNull();
});

test("only the reviews left last are kept, and nothing else in storage is touched", () => {
  const storage = keptInMemory();
  storage.keep("theme", "dark");
  for (let i = 0; i < 20; i++) keepSeen(storage, `/r/${i}/`, seen(`b${i}`), i);
  expect(storage.keys()).toHaveLength(13); // twelve reviews and the theme
  expect(readSeen(storage, "/r/7/", 20)).toBeNull();
  expect(readSeen(storage, "/r/8/", 20)?.branch).toBe("b8");
  expect(storage.read("theme")).toBe("dark");
});

test("something unreadable in its place is a first load", () => {
  const storage = keptInMemory();
  for (const junk of ["{", "null", "[]", '{"seen":{}}']) {
    storage.keep("nit.seen:/r/a/", junk);
    expect(readSeen(storage, "/r/a/", 0)).toBeNull();
  }
});

function tab(value: string | null) {
  let handed = value;
  const session = {
    getItem: () => handed,
    setItem: (_: string, next: string) => {
      handed = next;
    },
    removeItem: () => {
      handed = null;
    },
  };
  return () => session;
}

const step = { label: "Checking it out", startedAt: 0, done: true, ms: 900 };

test("a review takes the steps it was opened with once, and only its own", () => {
  const mine = tab(JSON.stringify({ path: "/r/a/", steps: [step] }));
  expect(takeOpened("/r/a/", mine)).toEqual([step]);
  expect(takeOpened("/r/a/", mine)).toEqual([]);
  expect(takeOpened("/r/a/", tab(JSON.stringify({ path: "/r/b/", steps: [step] })))).toEqual([]);
  expect(takeOpened("/r/a/", tab("not json"))).toEqual([]);
});
