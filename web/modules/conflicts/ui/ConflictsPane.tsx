import { useDebouncedValue } from "@tanstack/react-pacer/debouncer";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { FilePath } from "~/modules/diff/ui/FileHeaderParts";
import { openDocs } from "~/modules/docs/toc";
import { UpdateBadge } from "~/modules/updates/ui/UpdateBadge";
import { api, base as reviewBase } from "~/shared/server/api";
import { conflictFileQuery, useConflicts } from "~/shared/server/query";
import type { ConflictFile } from "~/shared/server/types";
import { IActionRegistry } from "~/shared/services/action-registry";
import { INotificationService } from "~/shared/services/notification-service";
import { useService, useServices } from "~/shared/state/service";
import { setState, useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import {
  ArrowLeft,
  Check,
  Help,
  MagicWand,
  NavArrowDown,
  NavArrowUp,
  Refresh,
  Undo,
  WarningTriangle,
} from "~/ui/icons";
import { Tooltip } from "~/ui/Tooltip";
import {
  canMoveConflict,
  markGenerated,
  markResolved,
  moveConflict,
  openConflicts,
  picksOf,
  regionsOf,
  resultOf,
  startOver,
  takeFile,
  undo,
  useWriting,
} from "../session";
import type { Operation } from "../sides";
import { AbortMerge, doing, FileSwitcher, FilesColumn } from "./ConflictFiles";
import { MergedFile } from "./MergedFile";
import { ResolvedFile } from "./ResolvedFile";
import { WholeFile } from "./WholeFile";

const MARKER = /^(<<<<<<<|=======|>>>>>>>|\|\|\|\|\|\|\|)( |$)/m;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/**
 * A merge, rebase, cherry-pick or revert that stopped on conflicts: the files in conflict with the
 * open one's conflicts under it, and beside them the file, each side of a conflict as its diff
 * against the base and the result under them. A file alone needs no list, so it has the whole
 * width. Nothing is written until a file is marked resolved; nit never commits or continues.
 */
export function ConflictsPane() {
  const notifications = useService(INotificationService);
  const conflicts = useConflicts();
  const path = useStore((s) => s.conflict.path);
  const narrow = useStore((s) => s.narrow);
  const op = conflicts?.operation ?? null;
  const files = conflicts?.files ?? [];
  const current = files.find((f) => f.path === path);

  // The operation ended (finished or aborted in the terminal): nothing left to show here.
  const was = useRef<string | null>(null);
  useEffect(() => {
    if (op) was.current = op.kind;
    else if (conflicts && was.current) {
      notifications.notify(`The ${was.current} ended, so the conflict view closed.`);
      setState({ view: "review" });
    }
  }, [op, conflicts, notifications]);
  // The file in focus left the list (resolved outside nit): move to one that is there.
  useEffect(() => {
    if (files.length && !files.some((f) => f.path === path)) openConflicts();
  }, [files, path]);

  if (!op) return <main className="min-w-0 flex-1 bg-page" />;
  return (
    <>
      {narrow || files.length === 1 ? null : <FilesColumn op={op} files={files} path={path} />}
      {current?.resolved ? (
        <Pane
          path={current.path}
          actions={
            <Button
              size="sm"
              onClick={() => startOver(current.path).catch((e) => notifications.error(message(e)))}
              aria-label="Put back in conflict"
            >
              <Undo width={14} height={14} /> <span className="@max-md/pane:hidden">Put back in conflict</span>
            </Button>
          }
        >
          <ResolvedFile
            key={current.path}
            file={current}
            op={op}
            narrow={narrow}
            finish={files.every((f) => f.resolved) ? `git ${op.kind} --continue` : null}
            toMake={files.filter((f) => f.made === "stale" || f.made === "unstaged").length}
          />
        </Pane>
      ) : current ? (
        <FileView key={current.path} path={current.path} op={op} narrow={narrow} />
      ) : (
        <main className="min-w-0 flex-1 bg-page" />
      )}
    </>
  );
}

type PaneProps = { path: string; actions?: ReactNode; children?: ReactNode };

/**
 * The file's frame: the diff pane's header, with what this file can do on the right. It is the same
 * shape while the file loads. Without a list beside it, the header has the list's own: the way back,
 * and for a file alone what git is doing and how to abort it.
 */
function Pane({ path, actions, children }: PaneProps) {
  const narrow = useStore((s) => s.narrow);
  const conflicts = useConflicts();
  const op = conflicts?.operation;
  const alone = !narrow && op && conflicts.files.length === 1 ? op : null;
  return (
    <main className="@container/pane flex min-w-0 flex-1 flex-col bg-page">
      <header className="flex h-9 shrink-0 items-center gap-2 px-3 shadow-hairline-b @2xl/pane:gap-3">
        {narrow || alone ? (
          <IconButton size="sm" label="Back to the review" keys="Esc" onClick={() => setState({ view: "review" })}>
            <ArrowLeft />
          </IconButton>
        ) : null}
        <UpdateBadge />
        {narrow ? <FileSwitcher path={path} /> : <FilePath path={path} />}
        {alone ? <span className="min-w-0 truncate text-caption text-ink-3">{doing(alone)}</span> : null}
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          {alone?.kind === "merge" ? <AbortMerge /> : null}
          {actions}
          <IconButton size="sm" label="Docs: merge conflicts" keys="F1" onClick={() => openDocs("merge-conflicts")}>
            <Help />
          </IconButton>
        </div>
      </header>
      {children}
    </main>
  );
}

function FileView({ path, op, narrow }: { path: string; op: Operation; narrow: boolean }) {
  const notifications = useService(INotificationService);
  const query = useQuery(conflictFileQuery(path));
  const file = query.data;
  const at = useStore((s) => s.conflict.at);
  const all = useStore((s) => s.conflict.picks);
  const canUndo = useStore((s) => s.conflict.undo.length > 0);
  const writing = useWriting(path);
  const regions = regionsOf(file);
  const picks = picksOf(file, all);
  const result = file ? resultOf(file, picks) : null;
  const failed = (e: unknown) => notifications.error(message(e));
  // Open conflicts a rule resolves: what the wand would do.
  const ready = regions.filter((r, i) => r.rule && !picks[i]).length;
  const services = useServices();
  const runAction = (id: string) =>
    services
      .get(IActionRegistry)
      .actions.find((a) => a.id === id)
      ?.run(services);

  if (!file) return <Pane path={path} />;
  if (!file.chunks)
    return (
      <Pane path={path}>
        <WholeFile file={file} op={op} narrow={narrow} onTake={(side) => void takeFile(side).catch(failed)} />
      </Pane>
    );
  // The list and this file's conflicts come in with the renders above.
  const movable = canMoveConflict();
  const index = Math.min(at, regions.length - 1);
  if (!regions[index]) return <Pane path={path} />;

  return (
    <Pane
      path={path}
      actions={
        <>
          <Checks path={path} result={result} open={picks.filter((p) => !p).length} />
          <IconButton
            size="sm"
            label={ready ? `Resolve ${ready} of the open conflicts by rule` : "No rule applies to the open conflicts"}
            keys="w"
            disabled={!ready}
            explained
            onClick={() => runAction("conflict-wand")}
            className="relative"
          >
            <MagicWand />
            {ready ? (
              <span className="absolute -top-0.5 -right-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-chip bg-accent-solid px-0.5 font-mono text-micro font-medium text-on-accent">
                {ready}
              </span>
            ) : null}
          </IconButton>
          <IconButton
            size="sm"
            label={canUndo ? "Undo the last pick" : "Nothing to undo"}
            keys="u"
            disabled={!canUndo}
            explained
            onClick={undo}
          >
            <Undo />
          </IconButton>
          {movable ? (
            <>
              {regions.length > 1 ? (
                <span className="text-caption text-ink-3 tabular-nums @max-xl/pane:hidden">
                  Conflict <span className="text-ink-2">{index + 1}</span> of {regions.length}
                </span>
              ) : null}
              <span className="flex">
                <IconButton size="sm" label="Previous conflict" keys="p" onClick={() => moveConflict(-1)}>
                  <NavArrowUp />
                </IconButton>
                <IconButton size="sm" label="Next conflict" keys="n" onClick={() => moveConflict(1)}>
                  <NavArrowDown />
                </IconButton>
              </span>
            </>
          ) : null}
          <Tooltip
            label={
              result == null
                ? "Pick a side for every conflict first: then this writes the file and stages it"
                : "Write the file with these picks and stage it"
            }
            keys="Mod+Enter"
          >
            <Button
              tone={result == null ? "secondary" : "primary"}
              size="sm"
              disabled={result == null}
              explained
              loading={writing}
              onClick={() => void markResolved().catch(failed)}
            >
              <Check width={14} height={14} weight="bold" /> Mark resolved
            </Button>
          </Tooltip>
        </>
      }
    >
      {file.remade ? <Remade path={path} remade={file.remade} /> : null}
      <MergedFile
        key={file.seen}
        file={file}
        picks={picks}
        index={index}
        op={op}
        narrow={narrow}
        onResolve={() => void markResolved().catch(failed)}
      />
    </Pane>
  );
}

/**
 * Above a file nothing calls generated, whose past merges were never its two sides put
 * together: the reader says whether a tool writes it. Yes goes into the repository's own
 * `.nit/config.toml`; no is remembered in this browser.
 */
function Remade({ path, remade }: { path: string; remade: NonNullable<ConflictFile["remade"]> }) {
  const notifications = useService(INotificationService);
  const key = `nit:written-by-hand:${reviewBase}:${path}`;
  const [declined, setDeclined] = useState(() => {
    try {
      return localStorage.getItem(key) !== null;
    } catch {
      return false; // storage is blocked: ask again next time
    }
  });
  if (declined) return null;
  const no = () => {
    try {
      localStorage.setItem(key, "1");
    } catch {
      // storage is blocked: the answer lasts for this visit
    }
    setDeclined(true);
  };
  const yes = () =>
    markGenerated(path)
      .then((file) => notifications.notify(`Added to ${file}. Commit it to share.`))
      .catch((e) => notifications.error(message(e)));
  return (
    <div className="flex min-h-9 items-center gap-2 bg-orange-tint px-3 py-1 text-body text-ink shadow-hairline-b">
      <Refresh width={14} height={14} className="shrink-0 text-orange" />
      <span className="min-w-0 flex-1">
        Made by a tool? In {remade.novel} of its last {remade.merges} merges the result had lines neither side wrote.
      </span>
      <Button size="sm" onClick={yes}>
        Set aside as generated
      </Button>
      <Button tone="ghost" size="sm" onClick={no}>
        No
      </Button>
    </div>
  );
}

/** What code can tell about the whole result, once every conflict in the file has one. */
function Checks({ path, result, open }: { path: string; result: string | null; open: number }) {
  const [text] = useDebouncedValue(result, { wait: 250 });
  const checked = useQuery({
    queryKey: ["conflict-check", path, text],
    queryFn: () => api.checkConflict(path, text ?? ""),
    enabled: text != null,
    retry: false,
    gcTime: 0,
  }).data;
  if (result == null)
    return <span className="pr-1 text-caption text-ink-3 tabular-nums @max-lg/pane:hidden">{open} left</span>;
  const wrong = [
    MARKER.test(result) ? "a conflict marker is left in the result" : "",
    checked?.syntax ? `line ${checked.syntax} does not parse` : "",
    checked?.duplicates.length ? `declared twice: ${checked.duplicates.join(", ")}` : "",
  ].filter(Boolean);
  const label = wrong.length
    ? `The result: ${wrong.join("; ")}`
    : checked
      ? "The result parses and declares nothing twice"
      : "No conflict markers left";
  return (
    <Tooltip label={label}>
      <span
        className={`flex size-6 items-center justify-center ${wrong.length ? "text-orange" : "text-green"}`}
        role="img"
        aria-label={label}
      >
        {wrong.length ? <WarningTriangle /> : <Check weight="bold" />}
      </span>
    </Tooltip>
  );
}
