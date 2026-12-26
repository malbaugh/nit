import { useQuery } from "@tanstack/react-query";
import { type ChangedFile, kindOf, riskOf } from "~/modules/files/change-parts";
import { Breakdown, TO_REVIEW } from "~/modules/files/ui/Breakdown";
import { Markdown } from "~/modules/markdown/ui/Markdown";
import { baseLabel } from "~/modules/review/base-service";
import { LEVEL, NO_RISKS_WHY, readLine, riskLine, riskWhy } from "~/modules/review/rating";
import { Ring } from "~/modules/review/ui/RatingView";
import { msOf } from "~/shared/lib/date";
import type { RecentReview, ReviewMap } from "~/shared/server/api";
import { reviewMapQuery } from "~/shared/server/query";
import type { Rating } from "~/shared/server/types";
import { Button, ButtonKey, IconButton } from "~/ui/Button";
import { Archive, ChatBubble, OpenNewWindow, ShieldCheck, Undo, WarningTriangle, Xmark } from "~/ui/icons";
import { keyLabel } from "~/ui/keys";
import { Waiting } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";
import { type Entry, REVIEWED } from "../entries";
import { ago, RUNNING, readWords } from "./rows";

/** The review you are on, before you open it: what to look closely at, what it changes and how far you got. */
export function Peek({
  entry,
  review,
  onOpen,
  onArchive,
  onClose,
}: {
  entry: Entry;
  /** What nit knows of it, once it was opened here. */
  review: RecentReview | undefined;
  onOpen: () => void;
  onArchive: () => void;
  onClose: () => void;
}) {
  const pr = entry.kind === "waiting" ? entry.pr : null;
  const elsewhere = pr && !pr.clone && !pr.review;
  const number = pr?.number ?? review?.pr;
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      {/* As tall as the list's header beside it. */}
      <header className="flex h-11 shrink-0 items-center gap-2 pr-2 pl-5 text-caption text-ink-3">
        <span className="min-w-0 flex-1 truncate">
          {pr?.repo ?? review?.repo ?? review?.folder}
          {number ? <span className="tabular-nums"> #{number}</span> : null}
        </span>
        <IconButton label="Close the preview" keys="Space" onClick={onClose}>
          <Xmark />
        </IconButton>
      </header>
      <div className="flex min-h-0 flex-1 flex-col scrolls px-5 pb-5">
        <About pr={pr} review={review} onReopen={onOpen} />
        {elsewhere ? (
          <p className="mt-4 text-caption text-pretty text-ink-3">Run nit in a clone of {pr.repo} to review it here.</p>
        ) : null}
      </div>
      <footer className="flex h-11 shrink-0 items-center gap-2 px-3 shadow-hairline-t">
        {review ? <Underway review={review} /> : null}
        <span className="flex-1" />
        {entry.kind === "review" ? (
          <IconButton label={entry.review.archived ? "Bring back" : "Archive"} keys="e" onClick={onArchive}>
            {entry.review.archived ? <Undo /> : <Archive />}
          </IconButton>
        ) : null}
        <OpenButton elsewhere={!!elsewhere} isStarted={!!review?.progress?.viewed} onOpen={onOpen} />
      </footer>
    </div>
  );
}

/** Opens it here, or on GitHub when it is not on this machine (`elsewhere`). */
function OpenButton({ elsewhere, isStarted, onOpen }: { elsewhere: boolean; isStarted: boolean; onOpen: () => void }) {
  if (elsewhere)
    return (
      <Button tone="primary" onClick={onOpen}>
        Open on GitHub
        <OpenNewWindow width={14} height={14} />
      </Button>
    );
  return (
    <Button tone="primary" onClick={onOpen}>
      {isStarted ? "Continue review" : "Open review"}
      <ButtonKey tone="primary">{keyLabel("Enter")}</ButtonKey>
    </Button>
  );
}

type Pull = Extract<Entry, { kind: "waiting" }>["pr"];

/** What it is: its title and facts, how large, what its author says, and the files in it. */
function About({ pr, review, onReopen }: { pr: Pull | null; review: RecentReview | undefined; onReopen: () => void }) {
  const body = pr?.body?.trim();
  const facts = pr ? pullFacts(pr) : review ? reviewFacts(review) : [];
  return (
    <>
      <h2 className="text-title font-medium text-pretty text-ink">{pr?.title ?? review?.title ?? review?.branch}</h2>
      <p className="mt-0.5 text-caption text-ink-3">{facts.filter(Boolean).join(" · ")}</p>
      {review?.rating?.total ? <Rated rating={review.rating} /> : null}
      {body ? (
        <div className="mt-4">
          <Markdown source={body} />
        </div>
      ) : null}
      {review?.progress?.files ? <Change review={review} onReopen={onReopen} /> : null}
      {review || body ? null : <p className="mt-4 text-body text-ink-3">No description.</p>}
      {review?.progress && !review.progress.files ? (
        <p className="mt-4 text-body text-ink-3">Nothing has changed on this branch yet.</p>
      ) : null}
    </>
  );
}

/** The AI job running in it, and your comments still to post. */
function Underway({ review }: { review: RecentReview }) {
  return (
    <>
      {review.running ? <Waiting className="px-2 text-caption">{RUNNING[review.running]}</Waiting> : null}
      {review.drafts ? (
        <span className="flex items-center gap-1.5 px-2 text-caption text-ink-2 tabular-nums">
          <ChatBubble width={14} height={14} weight="fill" className="text-accent-ink" />
          {review.drafts} {review.drafts === 1 ? "comment" : "comments"} to post
        </span>
      ) : null}
    </>
  );
}

const pullFacts = (pr: Pull) => [
  pr.author,
  `updated ${since(msOf(pr.updatedAt))}`,
  pr.draft ? "draft" : null,
  pr.yourReview ? (REVIEWED[pr.yourReview] ?? "you reviewed") : null,
];

const reviewFacts = (r: RecentReview) => [
  // Without a pull request the branch is the title already.
  r.title ? r.branch : null,
  `against ${baseLabel(r.base)}`,
  `opened ${since(r.openedAt)}`,
];

const since = (ms: number) => {
  const time = ago(ms);
  return time === "now" ? "just now" : `${time} ago`;
};

/** How large it is, then what to look closely at in it. */
function Rated({ rating }: { rating: Rating }) {
  return (
    <section className="mt-3" aria-label="Look closely at">
      <p className="flex min-h-7 items-center gap-2 text-body text-ink">
        <Ring rating={rating} size={16} />
        {LEVEL[rating.level]} review
        <span className="text-ink-3 tabular-nums">{readLine(rating)}</span>
      </p>
      {rating.risks.length ? (
        <ul>
          {rating.risks.map((r) => (
            <Tooltip key={r.kind} label={riskWhy(r)}>
              <li className="flex min-h-7 items-start gap-2 py-1 text-body text-pretty text-ink">
                <WarningTriangle width={16} height={16} className="mt-0.5 shrink-0 text-orange" />
                {riskLine(r)}
              </li>
            </Tooltip>
          ))}
        </ul>
      ) : (
        <Tooltip label={NO_RISKS_WHY}>
          <p className="flex min-h-7 w-fit items-center gap-2 text-body text-ink-2">
            <ShieldCheck width={16} height={16} className="text-green" />
            Nothing stands out
          </p>
        </Tooltip>
      )}
    </section>
  );
}

/** Where there is to read in it, and how far you got. */
function Change({ review, onReopen }: { review: RecentReview; onReopen: () => void }) {
  // Asked for as you point at a row (Launchpad.tsx), so it is nearly always here already.
  const map = useQuery(reviewMapQuery(review.id)).data;
  return (
    <section aria-label="Files" className="mt-3">
      <p className="flex h-7 items-center text-caption text-ink-3 tabular-nums">
        {readWords(review.progress)}
        {map && map.total > map.files.length ? ` · the ${map.files.length} largest shown` : ""}
      </p>
      {map ? (
        <Breakdown
          files={mapped(map, review.rating)}
          telling={TO_REVIEW}
          onOpen={(f) =>
            review.reopen ? onReopen() : location.assign(`/r/${review.id}/?file=${encodeURIComponent(f.path)}`)
          }
        />
      ) : null}
    </section>
  );
}

function mapped(map: ReviewMap, rating: Rating | null): ChangedFile[] {
  const risk = riskOf(rating);
  return map.files.map((f) => ({
    path: f.path,
    add: f.add,
    del: f.del,
    kind: kindOf(f.category),
    viewed: f.viewed,
    ...risk(f.path),
    flagged: 0,
    comments: 0,
  }));
}
