import type { RecentReview } from "../platform/api";
import { count } from "../ui/size";
import { Tooltip } from "../ui/Tooltip";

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
