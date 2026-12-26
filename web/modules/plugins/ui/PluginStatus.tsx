import { Popover } from "@base-ui/react/popover";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { clockOf, timeOfDay } from "~/shared/lib/date";
import type { PluginRun } from "~/shared/server/answers";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { WarningCircle, Xmark } from "~/ui/icons";
import { Spinner, statusItem, useAfter } from "~/ui/marks";
import { PopupActions, PopupDetail, PopupTitle, StatusPopup } from "~/ui/StatusPopover";
import { faultCopy, IPluginsService } from "../plugins-service";

/** A command quicker than this shows nothing while it runs: a flash would only distract. */
const SHOW_RUNNING_AFTER_MS = 400;

/**
 * Each plugin's command in the status bar: what it's doing while it runs, then why it couldn't, in
 * the warning tone until it's dealt with. One place per plugin; its next run takes it over.
 */
export function PluginStatus() {
  const runs = useStore((s) => s.pluginRuns);
  return Object.values(runs).map((run) =>
    run.state === "running" ? <Running key={run.plugin} run={run} /> : <Fault key={run.plugin} run={run} />,
  );
}

function Running({ run }: { run: PluginRun }) {
  const shown = useAfter(run.startedAt + SHOW_RUNNING_AFTER_MS);
  if (!shown) return null;
  return (
    <span className="flex h-6 min-w-0 shrink-0 items-center gap-1.5 px-2 text-caption text-ink-2">
      <Spinner className="size-3" />
      <span className="truncate">{run.progress || run.title}</span>
    </span>
  );
}

function Fault({ run }: { run: PluginRun }) {
  const plugins = useService(IPluginsService);
  const [open, setOpen] = useState(false);
  const [showLog, setShowLog] = useState(false);
  const { title, detail, fixes } = faultCopy(run);
  const retryAt = run.fault?.retryAt ?? 0;
  const canRetry = useAfter(retryAt);
  return (
    <Popover.Root
      open={open}
      onOpenChange={(isOpen) => {
        setOpen(isOpen);
        if (!isOpen) setShowLog(false);
      }}
    >
      <Popover.Trigger className={statusItem("text-orange-ink")}>
        <WarningCircle width={12} height={12} />
        <span className="truncate">{run.title}</span>
      </Popover.Trigger>
      <StatusPopup className="w-[min(320px,calc(100vw-16px))] p-3">
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <PopupTitle>{title}</PopupTitle>
            {detail ? <PopupDetail>{detail}</PopupDetail> : null}
          </div>
          <IconButton label="Dismiss" size="sm" onClick={() => plugins.dismiss(run.plugin)}>
            <Xmark width={14} height={14} />
          </IconButton>
        </div>
        {showLog ? <Log plugin={run.plugin} /> : null}
        <PopupActions>
          {fixes.includes("log") && !showLog ? (
            <Button tone="ghost" onClick={() => setShowLog(true)}>
              Show the log
            </Button>
          ) : null}
          {fixes.includes("retry") ? (
            <Button
              disabled={!canRetry}
              explained={!canRetry}
              onClick={() => {
                setOpen(false);
                plugins.retry(run.plugin);
              }}
            >
              {canRetry ? "Try again" : `Try again at ${timeOfDay(retryAt)}`}
            </Button>
          ) : null}
          {fixes.includes("turn-on") ? (
            <Button tone="primary" onClick={() => plugins.turnOn(run.plugin)}>
              Turn back on
            </Button>
          ) : null}
        </PopupActions>
      </StatusPopup>
    </Popover.Root>
  );
}

/** The plugin's last lines, newest last. */
function Log({ plugin }: { plugin: string }) {
  const plugins = useService(IPluginsService);
  const { data: lines, error } = useQuery({
    queryKey: ["plugin-log", plugin],
    queryFn: () => plugins.log(plugin),
    staleTime: 0,
  });
  if (error) return <p className="mt-2 text-caption text-ink-3">The log couldn't be read: {error.message}</p>;
  if (!lines) return <Spinner className="mt-2 size-3" />;
  return (
    <pre className="mt-2 max-h-48 overflow-auto overscroll-none rounded-control bg-field p-2 font-mono text-micro whitespace-pre-wrap wrap-anywhere text-ink-2">
      {lines.length ? lines.slice(-LOG_LINES).map(line).join("\n") : "Nothing logged yet."}
    </pre>
  );
}

const LOG_LINES = 20;
const line = (l: { at: number; level: string; command: string | null; text: string }) =>
  `${clockOf(l.at)} ${l.level.padEnd(5)} ${l.command ?? ""} ${l.text}`.replace(/ {2,}/g, " ");
