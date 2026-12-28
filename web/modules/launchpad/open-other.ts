import { useQuery } from "@tanstack/react-query";
import { shortSha } from "~/shared/lib/words";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import { commitsQuery } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { showPage } from "~/shared/sheets";
import { useService } from "~/shared/state/service";
import { setState, useStore } from "~/shared/state/state";
import { useWork } from "~/ui/use-work";

/**
 * Opens another review of this repository in this window: a branch, a commit or a pull request.
 * `opening` is the one on its way, until the page leaves. `onFail` is told why, which one, and how to
 * try it again.
 */
export function useOpenOther(onFail: (why: string, target: string, again: () => void) => void) {
  const { isWorking, isDone, of, start } = useWork();
  const open = (target: string) =>
    start(async () => {
      try {
        const { id } = await api.openOther(target);
        location.assign(`/r/${id}/`);
      } catch (e) {
        onFail(reasonOf(e), target, () => open(target));
        throw e;
      }
    }, target);
  // Opened, its page is loading: still on its way until this one leaves.
  return { opening: isWorking || isDone ? of : null, open };
}

/** Opens the review of a commit, saying so when it didn't open, with a way to try again. */
export function useOpenCommit() {
  const notifications = useService(INotificationService);
  return useOpenOther((why, sha, again) => notifications.error(`${shortSha(sha)} didn't open`, { why, again }));
}

/**
 * Shows a commit that last changed a line: on the Commits page when it is one of this review's,
 * else in a review of its own. `isListed` says which a click does, for its words.
 */
export function useShowCommit() {
  const rev = useStore((s) => s.rev);
  const commits = useQuery(commitsQuery(rev)).data?.commits;
  const { opening, open } = useOpenCommit();
  const isListed = (sha: string) => !!commits?.some((c) => c.sha === sha);
  const show = (sha: string) => {
    if (!isListed(sha)) return void open(sha);
    setState({ pickedCommit: sha });
    showPage("commits");
  };
  return { opening, isListed, show };
}
