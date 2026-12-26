import { expect, test } from "bun:test";
import { Effect } from "effect";
import { counted } from "~/shared/lib/words";
import { Refused, type TrivyFinding, type TrivyScan } from "~/shared/server/answers";
import { Store } from "~/shared/state/service";
import { byVerdict, countOf, notesOf, type TrivyServer, TrivyService, verdictOf, verdictsSaid } from "./trivy-service";

const finding = (over: Partial<TrivyFinding> = {}): TrivyFinding => ({
  path: "package-lock.json",
  line: 18,
  end: 22,
  severity: "high",
  rule: "CVE-2024-4068",
  title: "braces: fails to limit the number of characters",
  url: null,
  ...over,
});

const scan = (over: Partial<TrivyScan> = {}): TrivyScan => ({
  seq: 1,
  state: "done",
  key: "k1",
  startedAt: 1000,
  tookMs: 400,
  findings: [],
  outside: 0,
  error: null,
  ...over,
});

function setUp(
  answer: Effect.Effect<{ scan: TrivyScan | null }, Refused> = Effect.succeed({ scan: scan({ state: "running" }) }),
) {
  const state = new Store<{ trivy: TrivyScan | null; trivyOpen: boolean }>({ trivy: null, trivyOpen: false });
  const asked: boolean[] = [];
  const downloads: boolean[] = [];
  const server: TrivyServer = {
    scanTrivy: (again: boolean, download = false) => {
      asked.push(again);
      downloads.push(download);
      return answer;
    },
  };
  return { trivy: new TrivyService(state, server), asked, downloads, state: () => state.get() };
}

test("loading asks for the review's scan without scanning a kept one again", async () => {
  const { trivy, asked, state } = setUp();
  await trivy.load();
  expect(asked).toEqual([false]);
  expect(state().trivy?.state).toBe("running");
  expect(state().trivyOpen).toBe(false);
});

test("scanning from the palette scans again and opens what it finds", async () => {
  const { trivy, asked, state } = setUp();
  await trivy.scan();
  expect(asked).toEqual([true]);
  expect(state().trivyOpen).toBe(true);
});

test("only saying yes to the download lets Trivy download its database", async () => {
  const { trivy, asked, downloads, state } = setUp();
  await trivy.load();
  await trivy.scan();
  expect(downloads).toEqual([false, false]);
  await trivy.download();
  expect(asked.at(-1)).toBe(false);
  expect(downloads.at(-1)).toBe(true);
  expect(state().trivyOpen).toBe(true);
});

test("a scan's news from the live connection replaces the page's", async () => {
  const { trivy, state } = setUp();
  await trivy.load();
  trivy.handleEvent(scan({ seq: 2, findings: [finding()] }));
  expect(state().trivy?.findings).toHaveLength(1);
});

test("a scan's end that passes the answer starting it stays: the older answer doesn't undo it", async () => {
  const { trivy, state } = setUp(Effect.succeed({ scan: scan({ seq: 5, state: "running" }) }));
  trivy.handleEvent(scan({ seq: 6, state: "failed", error: "no database" }));
  await trivy.scan();
  expect(state().trivy?.state).toBe("failed");
});

test("a scan the server refuses shows as failed, in its words, with the way to scan again", async () => {
  const { trivy, state } = setUp(Effect.fail(new Refused("the review closed", "POST /api/trivy/scan", 503)));
  await trivy.scan();
  expect(state().trivy?.state).toBe("failed");
  expect(state().trivy?.error).toContain("the review closed");
  expect(state().trivyOpen).toBe(true);
});

test("the count names each severity found, worst first", () => {
  expect(countOf([])).toBe("No findings");
  expect(countOf([finding({ severity: "critical" }), finding(), finding({ rule: "b" })])).toBe(
    "3 findings: 1 critical, 2 high",
  );
  expect(countOf([finding({ severity: "low" })])).toBe("1 finding: 1 low");
});

test("a file's findings sit under their last line, those on the same lines together", () => {
  const notes = notesOf(
    [
      finding({ path: "package-lock.json", rule: "a", end: 37 }),
      finding({ path: "package-lock.json", rule: "b", end: 37, severity: "medium" }),
      finding({ path: "Dockerfile", end: 1 }),
    ],
    "package-lock.json",
  );
  expect([...notes.keys()]).toEqual([37]);
  expect(notes.get(37)?.map((f) => f.rule)).toEqual(["a", "b"]);
});

test("the co-review's word on a finding is matched by its path and rule", () => {
  const lodash = finding({ rule: "CVE-2021-23337" });
  const verdicts = [
    { path: "yarn.lock", rule: "CVE-2021-23337", matters: false, why: "other file" },
    { path: "package-lock.json", rule: "CVE-2021-23337", matters: true, why: "renderEmail calls _.template" },
  ];
  expect(verdictOf(verdicts, lodash)?.why).toBe("renderEmail calls _.template");
  expect(verdictOf(verdicts, finding({ rule: "CVE-1" }))).toBeNull();
  expect(verdictOf(undefined, lodash)).toBeNull();
});

test("what matters here comes first and what doesn't apply last, and the count says so", () => {
  const [a, b, c, d] = ["A", "B", "C", "D"].map((rule) => finding({ rule }));
  const verdicts = [
    { path: a.path, rule: "A", matters: false, why: "never called" },
    { path: c.path, rule: "C", matters: true, why: "called with the user's name" },
    { path: d.path, rule: "D", matters: false, why: "test only" },
  ];
  expect(byVerdict([a, b, c, d], verdicts).map((f) => f.rule)).toEqual(["C", "B", "A", "D"]);
  expect(verdictsSaid([a, b, c, d], verdicts)).toBe("The co-review says 1 matters here, 2 don't apply");
  expect(verdictsSaid([b], verdicts)).toBeNull();
});

test("a scan of 50,000 findings, each judged, is ordered, counted and placed in one pass each", () => {
  const n = 50_000;
  const levels = ["critical", "high", "medium", "low"] as const;
  const many = Array.from({ length: n }, (_, i) =>
    finding({ path: `f${i % 500}.json`, rule: `R${i}`, end: i % 97, severity: levels[i % 4] }),
  );
  // Every third matters, every third doesn't, the rest weren't judged.
  const verdicts = many
    .filter((_, i) => i % 3 !== 2)
    .map((f, i) => ({ path: f.path, rule: f.rule, matters: i % 2 === 0, why: "" }));
  const ranked = byVerdict(many, verdicts);
  expect(ranked.length).toBe(n);
  expect(verdictOf(verdicts, ranked[0])?.matters).toBe(true);
  expect(verdictOf(verdicts, ranked[n - 1])?.matters).toBe(false);
  expect(verdictsSaid(many, verdicts)).toBe(
    `The co-review says ${counted(Math.ceil(verdicts.length / 2), "matters", "matter")} here, ${counted(Math.floor(verdicts.length / 2), "doesn't", "don't")} apply`,
  );
  expect(countOf(many)).toBe("50,000 findings: 12500 critical, 12500 high, 12500 medium, 12500 low");
  const notes = notesOf(many, "f0.json");
  expect([...notes.values()].reduce((sum, at) => sum + at.length, 0)).toBe(n / 500);
});
