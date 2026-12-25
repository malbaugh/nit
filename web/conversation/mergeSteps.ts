import type { Check, GitHubState, MergeCheck } from "../platform/types";

type Ready = Extract<GitHubState, { status: "ready" }>;

/** `done` is out of the way, `stop` needs someone, `running` only time, `open` hasn't been done. */
export type StepState = "done" | "stop" | "running" | "open";
export type MergeStep = { id: "checks" | "review" | "merge"; state: StepState; said: string };

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const count = (checks: Check[], state: Check["state"]) => checks.filter((c) => c.state === state).length;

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
