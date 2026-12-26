import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { latestAnswer, ratingQuery } from "~/shared/server/query";
import type { Draft } from "~/shared/server/wire";
import { type State, useStore } from "~/shared/state/state";

/** The co-review proposals as the rating's key reads them: each, and whether it was dismissed. */
export const proposalsKey = (drafts: readonly Draft[]) =>
  drafts
    .filter((d) => d.proposal)
    .map((d) => `${d.id}${d.proposal?.dismissed ? "-" : ""}`)
    .join();

/**
 * How much the change asks of its reviewer: undefined while it is being worked out, null when it
 * can't be. When the code moves, the last answer stands until the new one is in.
 */
export function useRatingAnswer() {
  const rev = useStore((s) => s.rev);
  const proposals = useStore((s) => proposalsKey(s.drafts));
  const q = useQuery({ ...ratingQuery(rev, proposals), placeholderData: keepPreviousData });
  return q.isError ? null : q.data;
}

/** The same, for what has nothing to say until it is known. */
export const useRating = () => useRatingAnswer() ?? undefined;

/** The rating as `useRating` has it, for what is drawn outside React. */
export const ratingNow = (s: Pick<State, "rev" | "drafts">) =>
  latestAnswer(ratingQuery(s.rev, proposalsKey(s.drafts)).queryKey) ?? undefined;

/** The rating of the review as it is answered with. */
export const ratingOf = (rev: string, drafts: readonly Draft[]) => ratingQuery(rev, proposalsKey(drafts));
