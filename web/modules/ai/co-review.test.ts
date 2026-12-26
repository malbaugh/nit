import { expect, test } from "bun:test";
import type { CoReview, Draft } from "~/shared/server/types";
import { coReviewMarkdown, coReviewNotesFor } from "./co-review";

test("a co-review's notes for a file sit on their lines, and on the file when the diff doesn't show the line", () => {
  const report = {
    covered: [
      { path: "a.ts", note: "Read the hook and its one caller." },
      { path: "b.ts", note: "Read." },
    ],
    cleared: [
      {
        path: "a.ts",
        line: 24,
        concern: "Fills again after a clear",
        why: "The ref remembers the value.",
        evidence: [],
      },
      { path: "a.ts", line: 90, concern: "Unused export", why: "Used by b.ts.", evidence: [] },
      { path: "a.ts", line: null, concern: "No test", why: "Covered by the form's test.", evidence: [] },
    ],
    structure: {
      said: "",
      notes: [
        { path: "a.ts", line: 26, note: "The effect does two jobs." },
        { path: null, line: null, note: "x" },
      ],
    },
  } as unknown as CoReview;
  const notes = coReviewNotesFor(report, "a.ts", (line) => line <= 33);
  expect(notes.map((n) => [n.line, n.kind, n.about])).toEqual([
    [0, "read", undefined],
    [24, "cleared", undefined],
    [0, "cleared", 90],
    [0, "cleared", undefined],
    [26, "structure", undefined],
  ]);
  expect(coReviewNotesFor(report, "c.ts", () => true)).toEqual([]);
  expect(coReviewNotesFor(null, "a.ts", () => true)).toEqual([]);
  // A report from before structure notes existed.
  expect(coReviewNotesFor({ ...report, structure: undefined } as unknown as CoReview, "b.ts", () => true)).toHaveLength(
    1,
  );
});

test("the co-review as Markdown has every part it holds, and none it doesn't", () => {
  const report = {
    files: 3,
    summary: "A rate is applied to every charge.",
    covered: [{ path: "src/pay.ts", note: "the rate" }],
    traced: [{ what: "followed pay's 2 callers", evidence: ["src/checkout.ts:5"] }],
    cleared: [{ path: "src/pay.ts", line: 22, concern: "divides by zero", why: "the rate is never 0", evidence: [] }],
    unchecked: [{ path: null, what: "the Lint check is still running" }],
    untested: [{ path: "src/pay.ts", what: "`pay` changed, and no test uses it." }],
    unread: ["src/legacy.ts"],
    structure: { said: "The lookup is written twice.", notes: [] },
  } as unknown as CoReview;
  const finding = (line: number, body: string, proposal: object) =>
    ({ path: "src/pay.ts", start: line, end: line, body, proposal }) as unknown as Draft;
  const text = coReviewMarkdown(report, [
    finding(13, "issue: rate is undefined.\n\nMore.", { severity: "important" }),
    finding(15, "nitpick: logs.", { severity: "nit", dismissed: true }),
  ]);
  expect(text).toBe(
    [
      "# Co-review",
      "",
      "A rate is applied to every charge.",
      "",
      "Read 1 of 3 files.",
      "",
      "## Findings",
      "- `src/pay.ts:13` (important) issue: rate is undefined.",
      "- `src/pay.ts:15` (dismissed) nitpick: logs.",
      "",
      "## How it is built",
      "- The lookup is written twice.",
      "",
      "## Read",
      "- `src/pay.ts` the rate",
      "",
      "## Followed beyond the diff",
      "- followed pay's 2 callers (`src/checkout.ts:5`)",
      "",
      "## Checked, and fine",
      "- `src/pay.ts:22` divides by zero: the rate is never 0",
      "",
      "## Tests",
      "- `src/pay.ts` `pay` changed, and no test uses it.",
      "",
      "## Couldn't check",
      "- the Lint check is still running",
      "- Didn't say it read `src/legacy.ts`",
    ].join("\n"),
  );
  // Nothing to say is said in three lines, not in empty headings; a report from before nit read
  // the tests has no untested at all.
  const bare = { files: 2, summary: null, covered: [], traced: [], cleared: [], unchecked: [], unread: [] };
  expect(coReviewMarkdown(bare as unknown as CoReview, [])).toBe("# Co-review\n\nRead 0 of 2 files.");
});
