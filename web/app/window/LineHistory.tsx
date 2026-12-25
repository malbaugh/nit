import { useQuery } from "@tanstack/react-query";
import { ago } from "../../conversation/Comments";
import { showPage } from "../../conversation/sheets";
import { INotificationService } from "../../platform/notificationService";
import { blameQuery, commitsQuery } from "../../platform/query";
import { currentFileOf } from "../../platform/reviewService";
import { setState, useStore } from "../../platform/state";
import { useService } from "../../platform/useService";
import { GitCommit } from "../../ui/icons";
import { Spinner } from "../../ui/Spinner";
import { statusItem } from "../../ui/statusItem";
import { Tooltip } from "../../ui/Tooltip";
import { useOpenOther } from "../openOther";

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
