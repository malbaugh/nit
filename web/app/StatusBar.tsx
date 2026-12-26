import { useQuery } from "@tanstack/react-query";
import { AgentDesk } from "~/modules/ai/ui/AgentDesk";
import { CoReviewStatus } from "~/modules/ai/ui/CoReviewCard";
import { ago } from "~/modules/comments/review";
import { MergeChip } from "~/modules/files/ui/MergeChip";
import { useOpenOther } from "~/modules/launchpad/ui/StartList";
import { PluginStatus } from "~/modules/plugins/ui/PluginStatus";
import { onPullRequest } from "~/modules/pull-request/review-post-service";
import { currentFileOf, IReviewService } from "~/modules/review/review-service";
import { RatingButton } from "~/modules/review/ui/RatingView";
import { fileOrderOf, IViewedService, listedOf } from "~/modules/review/viewed-service";
import { IntelStatus } from "~/modules/symbols/ui/IntelStatus";
import { TrivyStatus } from "~/modules/trivy/ui/TrivyStatus";
import { UpdateBadge } from "~/modules/updates/ui/UpdateBadge";
import { blameQuery, commitsQuery } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { pageOf, showPage, showPane } from "~/shared/sheets";
import { useService } from "~/shared/state/service";
import { setState, useStore } from "~/shared/state/state";
import { count } from "~/ui/files";
import { GitCommit } from "~/ui/icons";
import { Spinner, statusItem } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";

const JOB = {
  review: "AI is reviewing",
  ask: "AI is answering",
  guide: "AI is ordering the files",
  learn: "AI is reading past reviews",
} as Record<string, string>;

/**
 * The review on the left: how far through it you are, what it takes, what stands in its way. The
 * file on the right: what AI does with it, the line you are on and its language. Each opens what
 * it is about. Between them, who last changed that line.
 */
export function StatusBar() {
  const inFile = useStore((s) => pageOf(s) === "files" && (s.files.length > 0 || s.browse !== null));
  return (
    <footer
      data-foot-bar
      className="@container/status relative z-20 flex h-6 shrink-0 items-center gap-3 bg-canvas px-1 whitespace-nowrap shadow-hairline-t"
    >
      <div className="flex shrink-0 items-center">
        <Viewed />
        <RatingButton />
        <MergeChip />
      </div>
      <div className="flex min-w-0 flex-1 items-center overflow-hidden">{inFile ? <LineHistory /> : null}</div>
      <div className="flex shrink-0 items-center">
        <TrivyStatus />
        <PluginStatus />
        <Running />
        <CoReviewStatus />
        <Agent />
        {inFile ? (
          <>
            <Position />
            <Intel />
          </>
        ) : null}
        <UpdateBadge />
      </div>
    </footer>
  );
}

/** How many of the changed files you have marked viewed, and the way to the next that isn't. */
function Viewed() {
  const viewed = useService(IViewedService);
  const total = useStore((s) => s.files.length);
  const done = useStore((s) => listedOf(s).viewed);
  const changed = useStore((s) => listedOf(s).changed);
  if (!total) return <span className={statusItem("text-ink-3 hover:bg-transparent")}>No changes</span>;
  const said = (
    <>
      <FileTrack />
      <span>
        {count(done)} of {count(total)} viewed
      </span>
    </>
  );
  return (
    <>
      {done === total ? (
        <span className={statusItem("text-ink-2 hover:bg-transparent")}>{said}</span>
      ) : (
        <Tooltip label="Open the next file you haven't viewed" keys="J" side="top">
          <button type="button" onClick={() => viewed.openNextUnviewed()} className={statusItem()}>
            {said}
          </button>
        </Tooltip>
      )}
      {changed ? (
        <Tooltip label="Changed since you marked them viewed. Open the next one" side="top">
          <button type="button" onClick={() => viewed.openNextChanged()} className={statusItem("text-orange-ink")}>
            {count(changed)} changed since
          </button>
        </Tooltip>
      ) : null}
    </>
  );
}

/** The most files the track has a mark each for: with more, it is one bar that fills. */
const MARKS = 16;

/**
 * The changed files as a row of marks in the list's order: viewed, changed since, or still to read,
 * the open one taller.
 */
function FileTrack() {
  const files = useStore((s) => s.files);
  const order = useStore(fileOrderOf);
  const viewed = useStore((s) => s.viewed);
  const changed = useStore((s) => s.changedSinceViewed);
  const current = useStore((s) => (pageOf(s) === "files" && !s.browse ? s.current : -1));
  const done = useStore((s) => listedOf(s).viewed);
  const read = done === files.length ? "bg-green" : "bg-accent";
  if (files.length > MARKS)
    return (
      <span aria-hidden className="h-1 w-16 overflow-hidden rounded-full bg-line-strong">
        <span
          className={`block size-full origin-left ${read}`}
          style={{ transform: `scaleX(${done / files.length})` }}
        />
      </span>
    );
  return (
    <span aria-hidden className="flex items-center gap-0.5">
      {order.map((i) => {
        const { name } = files[i];
        const isOpen = i === current;
        const unread = isOpen ? "bg-ink-2" : "bg-line-strong";
        const tone = changed.has(name) ? "bg-orange" : viewed.has(name) ? read : unread;
        return <span key={name} className={`w-1 rounded-full ${isOpen ? "h-3" : "h-1.5"} ${tone}`} />;
      })}
    </span>
  );
}

/** The line you are on, or how many you selected; a click goes to another by its number. */
function Position() {
  const review = useService(IReviewService);
  const said = useStore((s) => {
    if (s.browse) return `Line ${s.browse.line}`;
    const at = review.getSelection(s);
    if (!at) return "";
    const lines = at.end - at.start + 1;
    return lines > 1 ? `${count(lines)} lines selected` : `${at.side === "deletions" ? "Old line" : "Line"} ${at.end}`;
  });
  if (!said) return null;
  return (
    <Tooltip label="Go to line" side="top">
      <button type="button" onClick={() => setState({ palette: "line" })} className={statusItem()}>
        {said}
      </button>
    </Tooltip>
  );
}

/** What AI is doing now, in the words of the job; a click shows it. */
function Running() {
  const kind = useStore((s) =>
    s.job?.state === "running" ? s.job.kind : s.agent?.state === "running" ? "apply" : null,
  );
  if (!kind) return null;
  return (
    <button type="button" onClick={() => showPane("ai")} className={statusItem()}>
      <Spinner className="size-3" />
      {JOB[kind] ?? "AI is applying your comments"}
    </button>
  );
}

/** Your coding agent, where a review has no pull request to submit to. */
function Agent() {
  // Nor before GitHub has answered: it would go away again where there is a pull request.
  const isHidden = useStore(
    (s) => !s.github || onPullRequest(s) || s.agent?.state === "running" || s.job?.state === "running",
  );
  return isHidden ? null : <AgentDesk />;
}

function Intel() {
  const path = useStore((s) => s.browse?.path ?? currentFileOf(s)?.name);
  return path ? <IntelStatus path={path} /> : null;
}

/** Who last changed the line the cursor is on, when, and in which commit; a click shows that commit. */
export function LineHistory() {
  const path = useStore((s) => currentFileOf(s)?.name);
  // The old side's lines are gone: the change that took them is the review itself.
  // Before you move it, the cursor isn't drawn, and a line nobody can see has nothing to say.
  const line = useStore((s) =>
    s.browse || s.cursor === s.quietCursor || s.cursor?.side !== "additions" ? undefined : s.cursor.line,
  );
  return path && line ? <OfLine path={path} line={line} /> : null;
}

function OfLine({ path, line }: { path: string; line: number }) {
  const rev = useStore((s) => s.rev);
  const blame = useQuery(blameQuery(rev, path)).data;
  const commits = useQuery(commitsQuery(rev)).data?.commits;
  const notifications = useService(INotificationService);
  const { opening, open } = useOpenOther((why, sha, again) =>
    notifications.error(`${sha.slice(0, 7)} didn't open`, { why, again }),
  );
  const at = blame?.lines[line - 1];
  if (!blame || at === undefined) return null;
  if (at === null)
    return <span className={statusItem("text-ink-3 hover:bg-transparent")}>Line {line} isn't committed yet</span>;
  const { sha, author, subject, at: when } = blame.commits[at];
  const isListed = commits?.some((c) => c.sha === sha);
  const show = () => {
    if (!isListed) return void open(sha);
    setState({ pickedCommit: sha });
    showPage("commits");
  };
  return (
    <Tooltip
      label={isListed ? `Line ${line}: show the commit` : `Line ${line}: from before this change. Review its commit`}
      side="top"
    >
      <button
        type="button"
        data-about-cursor=""
        onClick={show}
        className={`${statusItem("text-ink-3 hover:text-ink")} shrink`}
      >
        {opening ? <Spinner /> : <GitCommit width={14} height={14} className="shrink-0" />}
        <span className="shrink-0">
          {author}, {ago(when)}
        </span>
        <span className="min-w-0 max-w-96 truncate">{subject}</span>
      </button>
    </Tooltip>
  );
}
