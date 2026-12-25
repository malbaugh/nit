import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { disposableTimeout, eachOf } from "../base/async";
import { api } from "../platform/api";
import { reasonOf } from "../platform/errors";
import { INotificationService } from "../platform/notificationService";
import { aboutQuery, launchpadQuery, setWaiting, waitingQuery } from "../platform/query";
import { useService } from "../platform/useService";
import { changes } from "./entries";

/** Reviews read at the same time: each reads a diff and what uses the code it changes. */
const AT_ONCE = 4;
/** How long the outcome stays beside the button. */
const SAID_MS = 4000;

type Progress = { read: number; of: number };

/**
 * Everything on the Launchpad, read anew: each of `reviews` from its folder, the pull requests from
 * GitHub (past the answer nit keeps) and nit's own version. A row changes as soon as its review is
 * read. `says` is what to show beside the button: how far it is, then what came of it.
 */
export function useRefresh(reviews: string[]) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const notifications = useService(INotificationService);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [outcome, setOutcome] = useState<string | null>(null);

  useEffect(() => {
    if (!outcome) return;
    const shown = disposableTimeout(() => setOutcome(null), SAID_MS);
    return () => shown.dispose();
  }, [outcome]);

  const now = () => ({
    reviews: queryClient.getQueryData(launchpadQuery.queryKey)?.reviews ?? [],
    waiting: queryClient.getQueryData(waitingQuery.queryKey),
  });

  /** The pull requests waiting for you. False when a host didn't answer, which the page says itself. */
  const askGitHub = async () => {
    await queryClient.cancelQueries({ queryKey: waitingQuery.queryKey });
    const found = await api.waiting(true);
    await setWaiting(found);
    for (const { host, why } of found.failed ?? []) notifications.error(`${host} didn't answer: ${why}`);
    const [out] = found.signedOut ?? [];
    if (out)
      notifications.notify(`Not signed in to ${out}`, {
        label: "Sign in",
        run: () => void navigate({ to: "/settings", search: { page: "connections" } }),
      });
    return !found.failed?.length;
  };

  /** Each review from its folder. False when one couldn't be read. */
  const readReviews = async () => {
    const failed: unknown[] = [];
    let read = 0;
    await eachOf(reviews, AT_ONCE, async (id) => {
      await api.readReview(id).catch((err) => failed.push(err));
      read += 1;
      setProgress({ read, of: reviews.length });
      await queryClient.refetchQueries({ queryKey: launchpadQuery.queryKey });
    });
    if (failed.length)
      notifications.error(failed.length === 1 ? "A review wasn't read" : `${failed.length} reviews weren't read`, {
        why: reasonOf(failed[0]),
      });
    return !failed.length;
  };

  const refresh = async () => {
    if (progress) return;
    const before = now();
    setOutcome(null);
    setProgress({ read: 0, of: reviews.length });
    const all = Promise.all([
      askGitHub(),
      readReviews(),
      queryClient.refetchQueries({ queryKey: launchpadQuery.queryKey }),
      queryClient.refetchQueries({ queryKey: aboutQuery.queryKey }),
    ]);
    await all
      .then(([asked, read]) => {
        const count = changes(before, now());
        if (count) setOutcome(`${count} changed`);
        else if (asked && read) setOutcome("Up to date");
      })
      .catch((err) => notifications.error((err as Error).message))
      .finally(() => setProgress(null));
  };

  const says = progress?.of ? `Reading ${Math.min(progress.read + 1, progress.of)} of ${progress.of}` : outcome;
  return { refresh, isRefreshing: !!progress, says };
}
