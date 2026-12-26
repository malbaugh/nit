import type { CoReview, Draft } from "~/shared/server/types";

/**
 * What the last co-review said about a place in a file short of a comment: a concern it looked
 * into and let go, a note on how the change is built, or what it read the file for.
 */
export type CoReviewNote = {
  /** The line on the new side it sits under; 0 is the file, above its first change. */
  line: number;
  kind: "cleared" | "structure" | "read";
  text: string;
  /** For a cleared concern: why it was let go. */
  why?: string;
  /** The line it was about, when that line isn't in the diff and the note sits on the file. */
  about?: number;
};

/**
 * The co-review's notes for `path`, each on its line when the diff shows that line (`shown`) and
 * on the file when it doesn't: said about the code, they are read on the code, not only in the
 * report. Proposed comments are not here: they are drafts, already on their lines.
 */
export function coReviewNotesFor(
  report: CoReview | null,
  path: string,
  shown: (line: number) => boolean,
): CoReviewNote[] {
  if (!report) return [];
  const at = (line: number | null) => (line && shown(line) ? { line } : { line: 0, ...(line ? { about: line } : {}) });
  const notes: CoReviewNote[] = [];
  for (const c of report.covered) if (c.path === path && c.note) notes.push({ line: 0, kind: "read", text: c.note });
  for (const c of report.cleared)
    if (c.path === path) notes.push({ ...at(c.line), kind: "cleared", text: c.concern, why: c.why });
  // A report saved before nit read the change's structure has none.
  for (const n of report.structure?.notes ?? [])
    if (n.path === path) notes.push({ ...at(n.line), kind: "structure", text: n.note });
  return notes;
}

const at = (path: string | null, line?: number | null) => (path ? `\`${path}${line ? `:${line}` : ""}\`` : "");

/**
 * The whole co-review as Markdown, for somewhere else: a pull request's description, a chat, a
 * note. On the page it is read in the code; this is the one place it is all in one piece.
 */
export function coReviewMarkdown(r: CoReview, findings: Draft[]) {
  const section = (title: string, lines: string[]) => (lines.length ? [`## ${title}`, ...lines, ""] : []);
  const state = (d: Draft) =>
    d.proposal?.dismissed ? "dismissed" : d.proposal?.severity === "important" ? "important" : "";
  return [
    "# Co-review",
    "",
    ...(r.summary ? [r.summary, ""] : []),
    `Read ${r.covered.length} of ${r.files} files.`,
    "",
    ...section(
      "Findings",
      findings.map((d) => {
        const tag = state(d);
        return `- ${at(d.path, d.start ? d.end : null)}${tag ? ` (${tag})` : ""} ${d.body.trim().split("\n")[0]}`;
      }),
    ),
    ...section("How it is built", [
      ...(r.structure?.said ? [`- ${r.structure.said}`] : []),
      ...(r.structure?.notes ?? []).map((n) => `- ${at(n.path, n.line)} ${n.note}`.replace("-  ", "- ")),
    ]),
    ...section(
      "Read",
      r.covered.map((c) => `- ${at(c.path)} ${c.note}`),
    ),
    ...section(
      "Followed beyond the diff",
      r.traced.map(
        (t) => `- ${t.what}${t.evidence.length ? ` (${t.evidence.map((e) => `\`${e}\``).join(", ")})` : ""}`,
      ),
    ),
    ...section(
      "Checked, and fine",
      r.cleared.map((c) => `- ${at(c.path, c.line)} ${c.concern}: ${c.why}`),
    ),
    ...section(
      "Tests",
      (r.untested ?? []).map((u) => `- ${at(u.path)} ${u.what}`.replace("-  ", "- ")),
    ),
    ...section("Couldn't check", [
      ...r.unchecked.map((u) => `- ${at(u.path)} ${u.what}`.replace("-  ", "- ")),
      ...(r.unread.length ? [`- Didn't say it read ${r.unread.map((p) => at(p)).join(", ")}`] : []),
    ]),
  ]
    .join("\n")
    .trimEnd();
}
