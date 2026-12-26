import type { RecentReview } from "~/shared/server/api";
import { count } from "~/ui/files";
import { GitBranch, GitPullRequest } from "~/ui/icons";
import { Tooltip } from "~/ui/Tooltip";

/**
 * What a row says about a review, on the Launchpad and in the menu bar panel. Kept apart from
 * both so the panel's page (menubar.tsx) loads these and not the Launchpad.
 */

export const RUNNING = {
  review: "Co-reviewing",
  ask: "Answering",
  guide: "Ordering the files",
  learn: "Reading past reviews",
  apply: "Applying comments",
};

export function ago(ms: number) {
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return "now";
  if (m < 60) return `${m}m`;
  if (m < 1440) return `${Math.round(m / 60)}h`;
  return `${Math.round(m / 1440)}d`;
}

/** The mark at the row's start: what it is, and whether it's live. */
export function Mark({ pr, live, ring = "ring-surface" }: { pr: boolean; live: boolean; ring?: string }) {
  return (
    <span className={`relative flex size-4 shrink-0 items-center justify-center ${live ? "text-ink-2" : "text-ink-3"}`}>
      {pr ? <GitPullRequest width={16} height={16} /> : <GitBranch width={16} height={16} />}
      {live ? (
        <span
          title="Open in a tab"
          className={`absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-green ring-2 ${ring}`}
        />
      ) : null}
    </span>
  );
}

/** The least a disc fills once you started: 1 file of 1,501 still shows. */
const STARTED = 0.12;

/** How far you got in words: the mark's tooltip and its name. */
export function readWords(progress: RecentReview["progress"]): string {
  if (!progress) return "Not opened here yet";
  if (!progress.files) return "No changes";
  if (progress.viewed >= progress.files) return "Every file viewed";
  return `${count(progress.viewed)} of ${count(progress.files)} files viewed`;
}

/** How much of the disc is filled, 0 to 1. */
export function readShare(progress: RecentReview["progress"]): number {
  if (!progress?.files || !progress.viewed) return 0;
  return Math.max(STARTED, Math.min(1, progress.viewed / progress.files));
}

/**
 * How far you got with a review, as the disc its row starts with: dashed until nit has opened it,
 * hollow until you view a file, then filling clockwise to a tick.
 */
export function ReadMark({ progress }: { progress: RecentReview["progress"] }) {
  const share = readShare(progress);
  const words = readWords(progress);
  return (
    <Tooltip label={words}>
      <svg
        role="img"
        aria-label={words}
        width={16}
        height={16}
        viewBox="0 0 16 16"
        fill="none"
        className={`shrink-0 ${share === 1 ? "text-green" : share ? "text-accent-ink" : "text-ink-3"}`}
      >
        {share === 1 ? (
          <>
            <circle cx={8} cy={8} r={7} fill="currentColor" />
            <path
              d="M5 8.25 7.1 10.3 11 6.1"
              stroke="var(--page)"
              strokeWidth={1.5}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </>
        ) : (
          <>
            <circle
              cx={8}
              cy={8}
              r={6.25}
              stroke="currentColor"
              strokeWidth={1.5}
              pathLength={24}
              strokeDasharray={progress?.files ? undefined : "1.4 1.6"}
              opacity={progress && !progress.files ? 0.6 : 1}
            />
            {share ? (
              // Half as wide as its stroke: the arc drawn is a full slice.
              <circle
                cx={8}
                cy={8}
                r={2}
                stroke="currentColor"
                strokeWidth={4}
                pathLength={1}
                strokeDasharray={`${share} 1`}
                transform="rotate(-90 8 8)"
              />
            ) : null}
          </>
        )}
      </svg>
    </Tooltip>
  );
}
