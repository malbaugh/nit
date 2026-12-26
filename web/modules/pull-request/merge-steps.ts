import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { counted } from "~/shared/lib/words";
import type { Check } from "~/shared/server/github";
import type { MergeCheck } from "~/shared/server/nit";
import { latestAnswer, mergeQuery } from "~/shared/server/query";
import { useLastSeen } from "~/shared/state/last-seen";
import { type ReadyGitHub, type State, useStore } from "~/shared/state/state";

/** `done` is out of the way, `stop` needs someone, `running` only time, `open` hasn't been done. */
export type StepState = "done" | "stop" | "running" | "open";
export type MergeStep = { id: "checks" | "review" | "merge"; state: StepState; said: string };

const inState = (checks: Check[], state: Check["state"]) => checks.filter((c) => c.state === state).length;

/**
 * What is wrong with an open pull request as you end your review: its failed checks, changes a
 * reviewer asked for, conflicts with its base. Nothing for one that is merged or closed.
 */
export function troubles(gh: Pick<ReadyGitHub, "pr" | "checks" | "decision">, merge?: MergeCheck): string[] {
  if (gh.pr.state !== "OPEN") return [];
  const failed = inState(gh.checks, "failure");
  const conflicts = merge?.conflicts?.length ?? 0;
  return [
    ...(failed ? [`${counted(failed, "check")} failed`] : []),
    ...(gh.decision === "CHANGES_REQUESTED" ? ["Changes requested"] : []),
    ...(conflicts ? [counted(conflicts, "merge conflict")] : []),
  ];
}

/** What stands between a pull request and its merge, in the order it is dealt with. */
export function mergeSteps(
  gh: Pick<ReadyGitHub, "pr" | "checks" | "decision" | "draft">,
  merge?: MergeCheck,
): MergeStep[] {
  const steps: MergeStep[] = [];
  if (gh.checks.length) {
    const failed = inState(gh.checks, "failure");
    const running = inState(gh.checks, "pending");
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
          ? { state: "stop" as const, said: counted(conflicts, "conflict") }
          : gh.draft
            ? { state: "open" as const, said: "Still a draft" }
            : { state: "open" as const, said: waiting ? "Waiting" : "Ready" }),
  });
  return steps;
}

/**
 * Whether the base may still be merged in: not for a pull request that was merged or closed. Not
 * before nit has heard of the pull request either: a warning that then goes away is worse than a
 * late one.
 */
const takesBase = ({ github }: Pick<State, "github">) =>
  !!github && (github.status !== "ready" || github.pr.state === "OPEN");

/** What merging the base in would do; undefined until it is known, and when it won't be merged in. */
export function useMergeCheck() {
  const rev = useStore((s) => s.rev);
  const takes = useStore(takesBase);
  const isLoading = useStore((s) => s.data === null);
  const lastSeen = useLastSeen();
  const { data } = useQuery({ ...mergeQuery(rev), enabled: !isLoading, placeholderData: keepPreviousData });
  const merge = (isLoading ? lastSeen?.merge : data) ?? undefined;
  return takes ? merge : undefined;
}

/** The same as `useMergeCheck`, for the file list's marks, which read the store when drawn. */
export const mergeCheck = (s: Pick<State, "github" | "rev">) =>
  takesBase(s) ? (latestAnswer(mergeQuery(s.rev).queryKey) ?? undefined) : undefined;
