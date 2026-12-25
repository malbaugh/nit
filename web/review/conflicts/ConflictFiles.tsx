import { Popover } from "@base-ui/react/popover";
import { useState } from "react";
import { IClipboardService } from "../../platform/clipboardService";
import { DEFAULT_WIDTHS, ILayoutService } from "../../platform/layoutService";
import { INotificationService } from "../../platform/notificationService";
import { useConflicts } from "../../platform/query";
import { setState, useStore } from "../../platform/state";
import type { Conflicts } from "../../platform/types";
import { useService } from "../../platform/useService";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { ArrowLeft, Check, Copy, NavArrowDown, Refresh, Undo } from "../../ui/icons";
import { POPUP } from "../../ui/Menu";
import { ProgressRing } from "../../ui/ProgressRing";
import { basename, dirname } from "../../ui/paths";
import { Resizer } from "../../ui/Resizer";
import { Tooltip } from "../../ui/Tooltip";
import { abortMerge, openConflicts, startOver } from "./session";
import { nameOf, type Operation } from "./sides";

export type Listed = Conflicts["files"][number];
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** What git is doing, with the sides by name: "ours" and "theirs" swap meaning in a rebase. */
const TITLE: Record<Operation["kind"], (op: Operation) => [verb: string, what: string, onto: string]> = {
  merge: (op) => ["Merging", nameOf(op.theirs), "into"],
  rebase: (op) => ["Rebasing", nameOf(op.theirs), "onto"],
  "cherry-pick": (op) => ["Picking", op.theirs.commit, "onto"],
  revert: (op) => ["Reverting", op.theirs.commit, "on"],
};

type Props = { op: Operation; files: Listed[]; path: string | null };

/** The left column, in the file list's place: what git is doing, and every path it left unmerged. */
export function FilesColumn({ op, files, path }: Props) {
  const layout = useService(ILayoutService);
  const width = useStore((s) => s.widths.files);
  const [verb, what, onto] = TITLE[op.kind](op);
  return (
    <aside
      className="relative flex min-h-0 max-w-[30vw] shrink-0 flex-col bg-canvas shadow-hairline-r"
      style={{ width }}
      aria-label="Files in conflict"
    >
      <Resizer
        edge="right"
        label="Resize the file list"
        value={width}
        min={200}
        max={layout.getMaxPanelWidth("files")}
        onChange={(px) => layout.setPanelWidth("files", px)}
        onReset={() => layout.setPanelWidth("files", DEFAULT_WIDTHS.files)}
      />
      <header className="@container/head flex h-9 shrink-0 items-center gap-2 px-3">
        <IconButton label="Back to the review" keys="Esc" onClick={() => setState({ view: "review" })}>
          <ArrowLeft />
        </IconButton>
        <div
          className="flex min-w-0 flex-1 items-baseline gap-1.5"
          title={`${verb} ${what} ${onto} ${nameOf(op.ours)}`}
        >
          <span className="shrink-0 text-body font-medium text-ink">{verb}</span>
          <span className="truncate font-mono text-caption text-ink-2">{what}</span>
          {/* What comes in names the merge. Where it goes is the branch you're on, which the Current chip
              names too, so a list short of room drops it. */}
          <span className="shrink-0 text-caption text-ink-3 @max-[17rem]/head:hidden">{onto}</span>
          <span className="truncate font-mono text-caption text-ink-2 @max-[17rem]/head:hidden">{nameOf(op.ours)}</span>
        </div>
      </header>
      <FilesInConflict op={op} files={files} path={path} />
    </aside>
  );
}

/** The files' place in a narrow window, which has no column for them: the file's name opens them, and the way to abort. */
export function FileSwitcher({ path }: { path: string }) {
  const conflicts = useConflicts();
  const [open, setOpen] = useState(false);
  const op = conflicts?.operation;
  if (!op) return null;
  const [verb, what] = TITLE[op.kind](op);
  const own = conflicts.files.filter((f) => !f.generated);
  const done = own.filter((f) => f.resolved).length;
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        aria-label={`${basename(path)}. Files in conflict, ${done} of ${own.length} resolved`}
        className="-ml-1 flex h-7 min-w-0 items-center gap-2 rounded-control px-2 text-body font-medium text-ink hover:bg-hover data-popup-open:bg-selected"
      >
        <ProgressRing value={own.length ? done / own.length : 1} />
        <span className="truncate">{basename(path)}</span>
        <NavArrowDown width={14} height={14} className="shrink-0 text-ink-3" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner className="z-50 outline-none" align="start" sideOffset={6} collisionPadding={8}>
          <Popover.Popup
            aria-label="Files in conflict"
            className={`${POPUP} flex max-h-[min(28rem,var(--available-height))] w-[min(20rem,calc(100vw-1rem))] flex-col overflow-hidden`}
          >
            <p className="truncate px-3.5 pt-3 pb-0.5 text-body font-medium text-ink">
              {verb} <span className="font-mono text-caption font-normal text-ink-2">{what}</span>
            </p>
            <FilesInConflict op={op} files={conflicts.files} path={path} onPick={() => setOpen(false)} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** How far the merge is, its files, and how it ends. */
function FilesInConflict({ op, files, path, onPick }: Props & { onPick?: () => void }) {
  const notifications = useService(INotificationService);
  const clipboard = useService(IClipboardService);
  // What a tool writes is set aside: its own group, and no part of the count of what to resolve.
  const own = files.filter((f) => !f.generated);
  const generated = files.filter((f) => f.generated);
  const done = own.filter((f) => f.resolved).length;
  const stale = generated.filter((f) => f.made === "stale" || f.made === "unstaged").length;
  const finish = `git ${op.kind} --continue`;
  // Aborting drops every resolution made so far: the first press asks, the second does it.
  const [aborting, setAborting] = useState(false);
  // Returned, so the button shows the abort under way.
  const abort = () => {
    if (!aborting) return setAborting(true);
    return abortMerge().catch((error) => {
      setAborting(false);
      notifications.error(error instanceof Error ? error.message : "Couldn't abort the merge.");
    });
  };
  return (
    <>
      <div className="flex h-7 shrink-0 items-center gap-2.5 pr-2 pl-3.5 text-caption text-ink-3">
        <Tooltip label={`${done} of ${own.length} files resolved, not counting generated files`}>
          <span className="flex shrink-0 items-center gap-1.5 whitespace-nowrap tabular-nums">
            <ProgressRing value={own.length ? done / own.length : 1} />
            <span>
              <span className={done ? "text-ink" : "text-ink-2"}>{done}</span> of {own.length} resolved
            </span>
          </span>
        </Tooltip>
      </div>
      <div className="min-h-0 flex-1 overflow-auto overscroll-none py-1">
        {own.map((f) => (
          <FileRow key={f.path} file={f} current={f.path === path} onPick={onPick} />
        ))}
        {generated.length ? (
          <div className="px-3.5 pt-3 pb-1 text-caption font-medium text-ink-3">Generated</div>
        ) : null}
        {generated.map((f) => (
          <FileRow key={f.path} file={f} current={f.path === path} onPick={onPick} />
        ))}
      </div>
      {/* nit stops at staged: the commit is yours, so the command to finish is here to copy. */}
      <footer className="flex h-9 shrink-0 items-center gap-1 px-3 shadow-hairline-t">
        {files.every((f) => f.resolved) ? (
          <>
            {stale ? (
              <Tooltip
                label={`${stale} generated ${stale === 1 ? "file is" : "files are"} still to be made again: run the command that makes ${stale === 1 ? "it" : "them"} before you finish`}
              >
                <span className="flex h-5 shrink-0 items-center gap-1 px-1 text-micro font-medium text-orange-ink tabular-nums">
                  <Refresh width={12} height={12} />
                  {stale}
                </span>
              </Tooltip>
            ) : null}
            <span className="min-w-0 flex-1 truncate font-mono text-caption text-ink-2">{finish}</span>
            <IconButton
              label="Copy the command that finishes it"
              size="sm"
              side="top"
              onClick={() => clipboard.copy(finish, "Command")}
            >
              <Copy />
            </IconButton>
          </>
        ) : (
          <span className="min-w-0 flex-1 text-caption leading-tight text-ink-3">
            Marking a file resolved stages it
          </span>
        )}
        {op.kind === "merge" ? (
          <Tooltip label="End the merge and put the checkout back as it was before it" side="top">
            <Button
              tone="ghost"
              size="sm"
              className={aborting ? "shrink-0 text-red-ink hover:text-red-ink" : "shrink-0"}
              onClick={abort}
              onBlur={() => setAborting(false)}
            >
              {aborting ? "Abort the merge?" : "Abort"}
            </Button>
          </Tooltip>
        ) : null}
      </footer>
    </>
  );
}

function FileRow({ file, current, onPick }: { file: Listed; current: boolean; onPick?: () => void }) {
  const notifications = useService(INotificationService);
  const picked = useStore((s) => s.conflict.picks[file.path]?.filter(Boolean).length ?? 0);
  const open = file.regions == null ? null : file.regions - picked;
  return (
    <div
      aria-current={current || undefined}
      className="group flex h-6 items-center gap-1.5 pr-3 pl-3.5 hover:bg-hover aria-current:bg-open-row"
    >
      <button
        type="button"
        onClick={() => {
          openConflicts(file.path);
          onPick?.();
        }}
        className="flex h-full min-w-0 flex-1 items-center gap-1.5 text-left text-body"
        title={file.path}
      >
        <span className={`shrink-0 ${file.resolved ? "text-ink-3" : "text-ink"}`}>{basename(file.path)}</span>
        <span className="min-w-0 truncate text-caption text-ink-3">{dirname(file.path).replace(/\/$/, "")}</span>
      </button>
      {file.resolved ? (
        <>
          <IconButton
            label="Put back in conflict, as it was"
            className="size-5! opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
            onClick={() => startOver(file.path).catch((e) => notifications.error(message(e)))}
          >
            <Undo width={14} height={14} />
          </IconButton>
          {file.made === "stale" || file.made === "unstaged" ? (
            <span
              className="flex shrink-0 text-orange"
              title={file.made === "stale" ? "Stale: not made again yet" : "Made again, not staged"}
            >
              <Refresh width={14} height={14} />
            </span>
          ) : (
            <Check width={14} height={14} weight="bold" className="shrink-0 text-green" />
          )}
        </>
      ) : file.generated ? (
        <span className="flex shrink-0 text-ink-3" title="A tool writes this file: take a side, then make it again">
          <Refresh width={14} height={14} />
        </span>
      ) : (
        <span
          className={`flex h-4 min-w-4 shrink-0 items-center justify-center font-mono text-micro font-medium tabular-nums ${open === 0 ? "text-green" : "text-red-ink"}`}
        >
          {open === 0 ? <Check width={12} height={12} weight="bold" /> : (open ?? "!")}
        </span>
      )}
    </div>
  );
}
