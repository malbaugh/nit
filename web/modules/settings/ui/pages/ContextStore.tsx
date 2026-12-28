import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { shortAgo } from "~/shared/lib/date";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import type { Executed } from "~/shared/server/nit";
import { contextQuery, queryClient } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button } from "~/ui/Button";
import { Chip } from "~/ui/marks";
import { Card, RepoPicker, Row, Section, useSettingsRepo } from "../controls/layout";

/** How many of the programs agents ran are listed; nit keeps 100. */
const LISTED = 20;

/**
 * What the agents' tools keep in this repository: answers worked out once and given again while
 * the code is the same, and the programs agents ran over the tools (code mode). Each can be
 * forgotten.
 */
export function ContextStore() {
  const { review } = useSettingsRepo();
  const q = useQuery({ ...contextQuery(review), enabled: !!review });
  const context = q.data;
  const notifications = useService(INotificationService);
  const forget = async (what: "answers" | "programs") => {
    try {
      await api.forgetContext(review, what);
      await queryClient.invalidateQueries({ queryKey: contextQuery(review).queryKey });
    } catch (e) {
      notifications.error(`Couldn't forget the ${what}`, { why: reasonOf(e), again: () => void forget(what) });
    }
  };
  // Kept for one repository: nothing to show before nit has reviewed one.
  if (!review) return null;
  return (
    <Section
      title="What the tools keep"
      about="In this repository, on this machine. Nothing is sent anywhere"
      action={<RepoPicker />}
    >
      <Card>
        <Row
          label="Kept answers"
          meta={context?.answers ? `${context.answers} · ${sizeOf(context.bytes)}` : undefined}
          doc="What the change can break, its diff and a name's uses, worked out once and given again while the code and its language servers are the same."
          find="context store cache kept answers facts memory forget"
        >
          {context?.answers ? (
            <Button tone="ghost" size="sm" className="-mr-1.5" onClick={() => forget("answers")}>
              Forget
            </Button>
          ) : null}
        </Row>
        <Row
          label="Programs agents ran"
          meta={context?.programs.length ? String(context.programs.length) : undefined}
          doc={
            context?.programs.length
              ? "The newest first: what each called, and how it ended."
              : "None yet. With code mode on, an agent can run one program over the tools in place of many calls."
          }
          find="code mode execute programs scripts agents ran audit"
        >
          {context?.programs.length ? (
            <Button tone="ghost" size="sm" className="-mr-1.5" onClick={() => forget("programs")}>
              Forget
            </Button>
          ) : null}
        </Row>
        {context?.programs.length ? (
          <ul className="flex flex-col gap-1 pb-3">
            {context.programs.slice(0, LISTED).map((run) => (
              <ProgramLine key={`${run.at}-${run.program.length}`} run={run} />
            ))}
          </ul>
        ) : null}
      </Card>
    </Section>
  );
}

/** One program an agent ran: what it called and how it ended, and the program itself when opened. */
function ProgramLine({ run }: { run: Executed & { at: number } }) {
  const [isOpen, setOpen] = useState(false);
  return (
    <li className="flex flex-col gap-1.5 text-caption text-ink-2">
      <div className="flex items-start gap-2">
        <span className="min-w-0 flex-1 text-pretty">{programLine(run)}</span>
        {run.failed ? <Chip tone="red">Failed</Chip> : null}
        <span className="shrink-0 text-ink-3 tabular-nums">{shortAgo(run.at)}</span>
        <Button
          tone="ghost"
          size="sm"
          className="-my-0.5 -mr-1.5"
          aria-expanded={isOpen}
          onClick={() => setOpen((o) => !o)}
        >
          {isOpen ? "Hide" : "Show"}
        </Button>
      </div>
      {isOpen ? (
        <pre className="max-h-64 scrolls rounded-control bg-inset p-2.5 font-mono text-caption whitespace-pre-wrap text-ink-2">
          {run.program}
          {run.failed ? `\n\n// ${run.failed.split("\n").join("\n// ")}` : ""}
        </pre>
      ) : null}
    </li>
  );
}

/** A program in a line: its tool calls by tool, how many failed, and how long it took. */
export function programLine(run: Pick<Executed, "calls" | "ms">): string {
  const by = new Map<string, number>();
  for (const c of run.calls) by.set(c.tool, (by.get(c.tool) ?? 0) + 1);
  const failed = run.calls.filter((c) => c.failed).length;
  const calls = run.calls.length
    ? `${run.calls.length} tool call${run.calls.length === 1 ? "" : "s"}: ${[...by].map(([t, n]) => `${t} ${n}`).join(", ")}`
    : "No tool calls";
  return `${calls}${failed ? ` (${failed} failed)` : ""} · ${(run.ms / 1000).toFixed(1)} s`;
}

/** Bytes as KB or MB. */
export function sizeOf(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
