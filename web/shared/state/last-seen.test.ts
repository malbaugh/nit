import { expect, test } from "bun:test";
import { keepSeen, type LastSeen, readSeen, takeOpened } from "./last-seen";

const HOUR = 60 * 60 * 1000;

function fakeStorage(): Storage {
  const kept = new Map<string, string>();
  return {
    get length() {
      return kept.size;
    },
    key: (i: number) => [...kept.keys()][i] ?? null,
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
    removeItem: (key: string) => void kept.delete(key),
    clear: () => kept.clear(),
  };
}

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
  const storage = fakeStorage();
  keepSeen(storage, "/r/a/", seen("a"), 0);
  expect(readSeen(storage, "/r/a/", 23 * HOUR)?.branch).toBe("a");
  expect(readSeen(storage, "/r/a/", 25 * HOUR)).toBeNull();
  expect(readSeen(storage, "/r/b/", 0)).toBeNull();
});

test("only the reviews left last are kept, and nothing else in storage is touched", () => {
  const storage = fakeStorage();
  storage.setItem("theme", "dark");
  for (let i = 0; i < 20; i++) keepSeen(storage, `/r/${i}/`, seen(`b${i}`), i);
  expect(storage.length).toBe(13); // twelve reviews and the theme
  expect(readSeen(storage, "/r/7/", 20)).toBeNull();
  expect(readSeen(storage, "/r/8/", 20)?.branch).toBe("b8");
  expect(storage.getItem("theme")).toBe("dark");
});

test("something unreadable in its place is a first load", () => {
  const storage = fakeStorage();
  for (const junk of ["{", "null", "[]", '{"seen":{}}']) {
    storage.setItem("nit.seen:/r/a/", junk);
    expect(readSeen(storage, "/r/a/", 0)).toBeNull();
  }
});

function storage(value: string | null) {
  let kept = value;
  return {
    getItem: () => kept,
    removeItem: () => {
      kept = null;
    },
  } as unknown as Storage;
}

const step = { label: "Checking it out", startedAt: 0, done: true, ms: 900 };

test("a review takes the steps it was opened with once, and only its own", () => {
  const mine = storage(JSON.stringify({ path: "/r/a/", steps: [step] }));
  expect(takeOpened(mine, "/r/a/")).toEqual([step]);
  expect(takeOpened(mine, "/r/a/")).toEqual([]);
  expect(takeOpened(storage(JSON.stringify({ path: "/r/b/", steps: [step] })), "/r/a/")).toEqual([]);
  expect(takeOpened(storage("not json"), "/r/a/")).toEqual([]);
});
