import type { Check, Draft, GitHubState, MergeCheck, Reply } from "~/shared/server/types";

const where = (d: Draft) =>
  d.start === 0 ? "File" : d.start === d.end ? `Line ${d.end}` : `Lines ${d.start}–${d.end}`;

/**
 * All drafts as one Markdown document, grouped by file in review order, ready to paste into a
 * GitHub review or hand to an agent. Suggestions become GitHub `suggestion` blocks.
 */
export function draftsAsMarkdown(drafts: Draft[], order: string[]) {
  const rank = new Map(order.map((p, i) => [p, i]));
  const sorted = [...drafts].sort((a, b) => (rank.get(a.path) ?? 1e9) - (rank.get(b.path) ?? 1e9) || a.start - b.start);
  const out: string[] = [];
  let file = "";
  for (const d of sorted) {
    if (d.path !== file) {
      file = d.path;
      out.push(`### \`${file}\``, "");
    }
    out.push(`**${where(d)}${d.side === "deletions" ? " (removed code)" : ""}**`, "");
    if (d.body.trim()) out.push(d.body.trim(), "");
    if (d.suggestion !== null) {
      const fence = fenceFor(d.suggestion);
      out.push(`${fence}suggestion`, d.suggestion, fence, "");
    }
  }
  return `${out.join("\n").trimEnd()}\n`;
}

/**
 * The fence for a block that holds `text`: backticks, three at least and one more than the
 * longest run of them in the text, so nothing in it closes the block early.
 */
export function fenceFor(text: string) {
  const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  return "`".repeat(Math.max(longest, 2) + 1);
}

const LABEL = /^\s*(nitpick|nit|question|blocking|suggestion|praise|issue|thought)\s*:\s*/i;

/** "nit: rename this" → label "nit", rest "rename this". */
export function splitLabel(body: string) {
  const m = body.match(LABEL);
  if (!m) return { label: null, rest: body };
  // The co-review writes the long word; it is the same label.
  const label = m[1].toLowerCase();
  return { label: label === "nitpick" ? "nit" : label, rest: body.slice(m[0].length) };
}

/**
 * A finding in a few words: its first sentence, without the label it opens with or Markdown's marks.
 * An underscore inside a word is the word's (`checks_off`), not emphasis.
 */
export function titleOf(body: string) {
  const text = splitLabel(body).rest.trim().split("\n")[0] ?? "";
  const sentence = /^.*?[.!?](?=\s|$)/.exec(text)?.[0] ?? text;
  return sentence.replace(/[`*]|(?<![\p{L}\p{N}])_+|_+(?![\p{L}\p{N}])/gu, "");
}

/** The last exchange: what you said and what was answered, whichever came last. */
const LAST = 2;

/**
 * The messages of a thread that fold: all between your comment and the last exchange. One alone
 * stays, since the line in its place would take nearly as much room.
 */
export const earlierOf = (replies: Reply[]) => (replies.length >= LAST + 2 ? replies.slice(0, -LAST) : []);

/** A comment's first line of words, for a folded one: bots open with HTML comments and tags. */
export const gist = (body: string) =>
  body
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<[^>]+>/g, "")
    .split("\n")
    .map((l) =>
      l
        .replace(/^\s*(#+|>|[-*+])\s+/, "")
        .replace(/[*_`~]/g, "")
        .trim(),
    )
    .find(Boolean) ?? "";

const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "narrow" });

export function ago(ms: number) {
  const s = Math.round((ms - Date.now()) / 1000);
  if (s > -45) return "just now";
  if (s > -3600) return rtf.format(Math.round(s / 60), "minute");
  if (s > -86400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86400), "day");
}

type Ready = Extract<GitHubState, { status: "ready" }>;

/** `done` is out of the way, `stop` needs someone, `running` only time, `open` hasn't been done. */
export type StepState = "done" | "stop" | "running" | "open";
export type MergeStep = { id: "checks" | "review" | "merge"; state: StepState; said: string };

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const count = (checks: Check[], state: Check["state"]) => checks.filter((c) => c.state === state).length;

/**
 * What is wrong with an open pull request as you end your review: its failed checks, changes a
 * reviewer asked for, conflicts with its base. Nothing for one that is merged or closed.
 */
export function troubles(gh: Pick<Ready, "pr" | "checks" | "decision">, merge?: MergeCheck): string[] {
  if (gh.pr.state !== "OPEN") return [];
  const failed = count(gh.checks, "failure");
  const conflicts = merge?.conflicts?.length ?? 0;
  return [
    ...(failed ? [`${plural(failed, "check")} failed`] : []),
    ...(gh.decision === "CHANGES_REQUESTED" ? ["Changes requested"] : []),
    ...(conflicts ? [plural(conflicts, "merge conflict")] : []),
  ];
}

/** What stands between a pull request and its merge, in the order it is dealt with. */
export function mergeSteps(gh: Pick<Ready, "pr" | "checks" | "decision" | "draft">, merge?: MergeCheck): MergeStep[] {
  const steps: MergeStep[] = [];
  if (gh.checks.length) {
    const failed = count(gh.checks, "failure");
    const running = count(gh.checks, "pending");
    steps.push({
      id: "checks",
      state: failed ? "stop" : running ? "running" : "done",
      said: failed ? `${failed} failed` : running ? `${running} running` : "All passed",
    });
  }
  steps.push({
    id: "review",
    state: gh.decision === "APPROVED" ? "done" : gh.decision === "CHANGES_REQUESTED" ? "stop" : "open",
    said:
      gh.decision === "APPROVED"
        ? "Approved"
        : gh.decision === "CHANGES_REQUESTED"
          ? "Changes requested"
          : gh.decision === "REVIEW_REQUIRED"
            ? "Required"
            : "",
  });
  const conflicts = merge?.conflicts?.length ?? 0;
  const waiting = steps.some((s) => s.state !== "done" && (s.id !== "review" || gh.decision));
  steps.push({
    id: "merge",
    ...(gh.pr.state === "MERGED"
      ? { state: "done" as const, said: "Merged" }
      : gh.pr.state === "CLOSED"
        ? { state: "stop" as const, said: "Closed" }
        : conflicts
          ? { state: "stop" as const, said: plural(conflicts, "conflict") }
          : gh.draft
            ? { state: "open" as const, said: "Still a draft" }
            : { state: "open" as const, said: waiting ? "Waiting" : "Ready" }),
  });
  return steps;
}
