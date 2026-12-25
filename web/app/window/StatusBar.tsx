import { AgentDesk } from "../../ai/AgentDesk";
import { CoReviewStatus } from "../../ai/CoReviewCard";
import { showPane } from "../../conversation/sheets";
import { stats } from "../../platform/lines";
import { onPullRequest } from "../../platform/reviewPostService";
import { currentFileOf } from "../../platform/reviewService";
import { useStore } from "../../platform/state";
import { useService } from "../../platform/useService";
import { IViewedService, listedOf } from "../../platform/viewedService";
import { MergeChip } from "../../review/files/MergeChip";
import { IntelStatus } from "../../review/outline/IntelStatus";
import { RatingButton } from "../../review/RatingView";
import { UpdateBadge } from "../../settings/UpdateBadge";
import { LineCounts } from "../../ui/LineCounts";
import { ProgressRing } from "../../ui/ProgressRing";
import { Spinner } from "../../ui/Spinner";
import { count } from "../../ui/size";
import { statusItem } from "../../ui/statusItem";
import { Tooltip } from "../../ui/Tooltip";
import { LineHistory } from "./LineHistory";

const JOB = {
  review: "AI is reviewing",
  ask: "AI is answering",
  guide: "AI is ordering the files",
  learn: "AI is reading past reviews",
} as Record<string, string>;

/** How the review stands, at a glance: how far through it you are on the left, what is running on the right. */
export function StatusBar() {
  return (
    <footer className="@container/status relative z-20 flex h-6 shrink-0 items-center justify-between bg-canvas px-1 whitespace-nowrap shadow-hairline-t">
      <div className="flex min-w-0 items-center overflow-hidden">
        <Viewed />
        <Size />
        <RatingButton />
        <MergeChip />
        <LineHistory />
      </div>
      <div className="flex shrink-0 items-center">
        <Running />
        <CoReviewStatus />
        <Intel />
        <Agent />
        <UpdateBadge />
      </div>
    </footer>
  );
}

/** How many of the changed files you have marked viewed; the ones changed since are a click away. */
function Viewed() {
  const viewed = useService(IViewedService);
  const total = useStore((s) => s.files.length);
  const done = useStore((s) => listedOf(s).viewed);
  const changed = useStore((s) => listedOf(s).changed);
  if (!total) return <span className={statusItem("text-ink-3 hover:bg-transparent")}>No changes</span>;
  return (
    <>
      <Tooltip label="Changed files you marked viewed, the hidden ones too" side="top">
        <span className={statusItem("text-ink-2 hover:bg-transparent")}>
          <ProgressRing value={done / total} size={12} />
          {count(done)} of {count(total)} viewed
        </span>
      </Tooltip>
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

/** The size of the change itself: generated files, tests and docs don't count. */
function Size() {
  const files = useStore((s) => s.files);
  const categories = useStore((s) => s.categories);
  if (!files.length) return null;
  let add = 0;
  let del = 0;
  for (const f of files) {
    if (categories[f.name]) continue;
    const n = stats(f);
    add += n.add;
    del += n.del;
  }
  return (
    <Tooltip label="Lines added and removed, without generated files, tests and docs" side="top">
      <span className={statusItem("hover:bg-transparent")}>
        <LineCounts add={add} del={del} />
      </span>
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
