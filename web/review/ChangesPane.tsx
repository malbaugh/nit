import { parsePatchFiles } from "@pierre/diffs";
import { FileDiff } from "@pierre/diffs/react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Fragment, useMemo } from "react";
import { gist } from "../conversation/gist";
import type { AnswerAt } from "../platform/agentNews";
import { IAgentService } from "../platform/agentService";
import { api } from "../platform/api";
import { stats } from "../platform/lines";
import { FIXED } from "../platform/query";
import { IReviewService } from "../platform/reviewService";
import { getState, setState, useStore } from "../platform/state";
import { useTheme } from "../platform/themeService";
import { useService } from "../platform/useService";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import { ArrowLeft, ChatLines, Undo } from "../ui/icons";
import { Kbd } from "../ui/Kbd";
import { LineCounts } from "../ui/LineCounts";
import { basename, dirname } from "../ui/paths";
import { HIGHLIGHTER } from "./Code";
import { DIFF_CSS } from "./code-view";

const keyOf = (a: AnswerAt) => `${a.id}-${a.at}`;

/** One set of changes: a pass's, or one answer's of your coding agent, with what the answer is to. */
type Changes = { key: string; patch: string; to: string | null };

/**
 * Only what AI changed: the diff between the snapshots before and after nit's own last pass, or
 * those around your coding agent's answers. Each answer's are under the comment it is to, so
 * what you edited between two of them is never in either.
 */
export function ChangesPane() {
  const agentService = useService(IAgentService);
  const review = useService(IReviewService);
  const run = useStore((s) => s.agent);
  // Your coding agent's changes for these answers, instead of nit's own last pass.
  const of = useStore((s) => s.changesOf);
  const style = useStore((s) => s.style);
  const { darkThemeName, lightThemeName, resolvedColorScheme } = useTheme();
  // Asked again whenever the pass changes; a pass seen before shows at once.
  const changes = useQuery({
    queryKey: of ? ["reply-changes", ...of.map(keyOf)] : ["agent-changes", run?.id, run?.after],
    queryFn: async (): Promise<Changes[]> =>
      of
        ? Promise.all(
            of.map(async (a) => ({
              key: `reply-${keyOf(a)}`,
              patch: await api.replyChanges(a.id, a.at),
              to: getState().drafts.find((d) => d.id === a.id)?.body ?? null,
            })),
          )
        : [{ key: `agent-${run?.id}`, patch: await api.agentChanges(), to: null }],
    placeholderData: keepPreviousData, // the last pass's changes stay until the new ones are in
    retry: false,
    ...FIXED,
  });
  const sets = changes.data ?? null;
  const error = changes.error ? String(changes.error) : null;

  const groups = useMemo(
    () =>
      (sets ?? []).map(({ key, patch, to }) => ({
        key,
        to,
        files: patch ? parsePatchFiles(patch, { cacheKeyPrefix: key }).flatMap((p) => p.files) : [],
      })),
    [sets],
  );
  const count = new Set(groups.flatMap((g) => g.files.map((f) => f.name))).size;
  const options = {
    theme: { dark: darkThemeName, light: lightThemeName },
    themeType: resolvedColorScheme,
    diffStyle: style,
    preferredHighlighter: HIGHLIGHTER,
    diffIndicators: "bars" as const,
    lineDiffType: "word-alt" as const,
    hunkSeparators: "line-info-basic" as const,
    disableFileHeader: true,
    unsafeCSS: DIFF_CSS,
  };
  const back = () => setState({ view: "review", changesOf: null });

  return (
    <main className="flex min-w-0 flex-1 flex-col bg-page">
      <header className="flex h-9 shrink-0 items-center gap-2 px-1.5 shadow-hairline-b">
        <IconButton label="Back to the review" size="sm" keys="Esc" onClick={back}>
          <ArrowLeft />
        </IconButton>
        <span className="text-body font-medium text-ink">{of ? "Your agent's changes" : "AI changes"}</span>
        <span className="text-caption text-ink-3 tabular-nums">
          {count} {count === 1 ? "file" : "files"}
        </span>
        <span className="ml-auto flex items-center gap-1.5">
          {!of && run?.state !== "undone" && count ? (
            <Button tone="ghost" size="sm" onClick={() => agentService.undo()}>
              <Undo width={14} height={14} /> Undo
            </Button>
          ) : null}
          <Kbd k="Esc" quiet />
        </span>
      </header>
      <div className="min-h-0 flex-1 scrolls px-4 py-3">
        {error ? <p className="text-body text-ink-3">{error}</p> : null}
        {sets !== null && !count && !error ? (
          <p className="text-body text-ink-3">The last AI pass didn't change any files.</p>
        ) : null}
        {groups.map((g) => (
          <Fragment key={g.key}>
            {/* The comment each set answers: one alone was opened from it, and needs no telling. */}
            {g.to && groups.length > 1 ? (
              <h2 className="mb-2 flex items-center gap-2 text-body text-ink-2">
                <ChatLines width={14} height={14} className="shrink-0 text-ink-3" />
                <span className="min-w-0 truncate">{gist(g.to)}</span>
              </h2>
            ) : null}
            {g.files.map((f) => {
              const { add, del } = stats(f);
              return (
                <section key={f.name} className="mb-4 overflow-hidden rounded-card shadow-raised">
                  <button
                    type="button"
                    onClick={() => {
                      const i = getState().files.findIndex((x) => x.name === f.name);
                      back();
                      if (i !== -1) review.openFile(i);
                    }}
                    className="flex h-9 w-full items-center gap-2 bg-surface px-3 text-left text-body shadow-hairline-b hover:wash-hover"
                  >
                    <span className="font-medium text-ink">{basename(f.name)}</span>
                    <span className="min-w-0 truncate text-ink-3">{dirname(f.name).replace(/\/$/, "")}</span>
                    <LineCounts add={add} del={del} className="ml-auto font-mono text-micro" />
                  </button>
                  <FileDiff fileDiff={f} options={options} />
                </section>
              );
            })}
          </Fragment>
        ))}
      </div>
    </main>
  );
}
