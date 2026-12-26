import { useMutation, useQueryClient } from "@tanstack/react-query";
import { counted } from "~/shared/lib/words";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import { launchpadQuery } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { type Entry, repoName, type useHomeChoices } from "./entries";

/** Reviews to put away or bring back, and what a toast calls them. */
type Archiving = { ids: string[]; archived: boolean; what: string };

const isArchivable = (e: Entry, repo: string): e is Entry & { kind: "review" } =>
  e.kind === "review" && e.repo === repo && !e.review.archived && !e.review.running;

/**
 * Puts reviews and repositories of the list `all` away, or brings them back, with a toast that
 * undoes it. `onRepoArchived`: a repository has just left the list.
 */
export function useArchiving(
  all: Entry[],
  choices: ReturnType<typeof useHomeChoices>,
  onRepoArchived: (repo: string) => void,
) {
  const notifications = useService(INotificationService);
  const queryClient = useQueryClient();
  const { mutate: setArchived } = useMutation({
    mutationFn: async ({ ids, archived }: Archiving) => {
      const answers = await Promise.allSettled(ids.map((id) => api.archiveReview(id, archived)));
      await queryClient.invalidateQueries({ queryKey: launchpadQuery.queryKey });
      const refused = answers.find((d) => d.status === "rejected");
      if (refused) throw refused.reason;
    },
    onError: (error, asked) =>
      notifications.error(`${asked.what} ${asked.archived ? "wasn't archived" : "didn't come back"}`, {
        why: reasonOf(error),
        again: () => setArchived(asked),
      }),
    onSuccess: (_, { archived, ...of }) => {
      if (archived) notifications.info(`Archived ${of.what}`, () => setArchived({ ...of, archived: false }));
    },
  });
  return {
    setRepoArchived: (repo: string, isArchived: boolean) => {
      choices.setArchived(repo, isArchived);
      if (!isArchived) return;
      onRepoArchived(repo);
      notifications.info(`Archived ${repoName(repo, all)}`, () => choices.setArchived(repo, false));
    },
    archiveReviews: (repo: string) => {
      const ids = all.filter((e) => isArchivable(e, repo)).map((e) => e.review.id);
      const what = `${counted(ids.length, "review")} of ${repoName(repo, all)}`;
      setArchived({ ids, what, archived: true });
    },
    archive: (e: Entry | undefined) => {
      if (e?.kind !== "review") return;
      const { id, title, branch, archived } = e.review;
      setArchived({ ids: [id], what: title ?? branch, archived: !archived });
    },
  };
}
