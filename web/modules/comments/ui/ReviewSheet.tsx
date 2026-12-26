import { type ReactNode, useEffect, useMemo, useRef } from "react";
import { IAgentService } from "~/modules/ai/agent-service";
import { IJobService } from "~/modules/ai/job-service";
import { CoReviewButton, ProChip, useProGate } from "~/modules/ai/ui/CoReviewButton";
import { CoReviewLine } from "~/modules/ai/ui/CoReviewCard";
import { baseLabel, baseName, otherThanPullRequest } from "~/modules/review/base-service";
import { textOfLines } from "~/modules/review/lines";
import { INavigationService } from "~/modules/review/navigation-service";
import { disposableTimeout } from "~/shared/lib/async";
import type { AskThread, Draft, Side, Thread } from "~/shared/server/types";
import { IClipboardService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { getState, setState, useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { EmptyList } from "~/ui/EmptyState";
import { basename, dirname } from "~/ui/files";
import { ChatLines, Copy, EditPencil, Lock, Sparks, WarningTriangle } from "~/ui/icons";
import { SidePanelBody } from "~/ui/SidePanel";
import { Kbd, Tooltip } from "~/ui/Tooltip";
import { IDraftsService } from "../drafts-service";
import { draftsAsMarkdown, splitLabel } from "../review";

const labelTone: Record<string, string> = {
  blocking: "text-red-ink inset-ring inset-ring-red/45",
  issue: "text-red-ink inset-ring inset-ring-red/45",
  question: "text-accent-ink inset-ring inset-ring-accent/45",
  suggestion: "text-green-ink inset-ring inset-ring-green/45",
  praise: "text-green-ink inset-ring inset-ring-green/45",
};

const where = (d: Draft) =>
  d.replyTo ? "Reply" : d.start === 0 ? "File" : d.start === d.end ? `${d.end}` : `${d.start}–${d.end}`;

/** First line of a comment as plain text, for the list. */
const preview = (body: string) =>
  (body.split("\n").find((l) => l.trim()) ?? "")
    .replace(/`|\*\*|__|~~/g, "")
    .replace(/^\s*(#+|>|[-*+]( \[[ xX]\])?)\s+/, "")
    .trim();

/** The start of an answer across its lines, for a two-line preview. */
const gist = (body: string) =>
  body
    .split("\n")
    .map((l) => preview(l))
    .filter(Boolean)
    .join(" ")
    .slice(0, 300);

function copyAll(clipboard: IClipboardService) {
  const { files } = getState();
  const drafts = getState().drafts.filter((d) => !d.proposal);
  clipboard.copy(
    draftsAsMarkdown(
      drafts,
      files.map((f) => f.name),
    ),
    `${drafts.length} ${drafts.length === 1 ? "comment" : "comments"} as Markdown`,
  );
}

/** Hands the comments to Claude instead of (or before) posting them. */
function ApplyButton({ primary = false }: { primary?: boolean }) {
  const agentService = useService(IAgentService);
  const count = useStore(
    (s) => s.drafts.filter((d) => !d.replyTo && !d.proposal && (d.body.trim() || d.suggestion !== null)).length,
  );
  const running = useStore((s) => s.agent?.state === "running");
  const gate = useProGate();
  return (
    <Tooltip
      label={
        running
          ? "AI is applying your comments"
          : count
            ? "Apply comments with AI"
            : "Write a comment first: AI makes the changes your comments ask for"
      }
      keys="Mod+Shift+a"
      side="top"
    >
      <Button
        tone={primary ? "primary" : "secondary"}
        size="sm"
        disabled={!count || running}
        explained
        onClick={() => gate(() => agentService.apply())}
      >
        <Sparks width={14} height={14} /> {running ? "Applying…" : "Apply with AI"}
        <ProChip onPrimary={primary} />
      </Button>
    </Tooltip>
  );
}

/** What GitHub and this checkout don't agree on, which decides where your comments land. */
function Behind() {
  const local = useStore((s) => (s.github?.status === "ready" ? s.github.local : null));
  const isMoved = useStore((s) => s.github?.status === "ready" && s.github.local.headSha !== s.github.pr.headSha);
  const otherBase = useStore(otherThanPullRequest);
  const base = useStore((s) => s.data?.base ?? "");
  if (!(local?.dirty || isMoved || otherBase)) return null;
  return (
    <div className="flex gap-2 bg-orange-tint px-3 py-2 text-caption text-ink-2 shadow-hairline-b">
      <WarningTriangle width={14} height={14} className="mt-px shrink-0 text-orange-ink" />
      <span>
        {otherBase
          ? `Compared with ${baseLabel(base)}, not the pull request's ${baseName(otherBase)}`
          : local?.dirty
            ? "You have uncommitted changes"
            : "Your branch isn't at the pull request's latest commit"}
        . Comments on lines GitHub can't find post as file comments that name the line.
      </span>
    </div>
  );
}

/** What you asked AI about the change, in the files' order. */
function Questions() {
  const asks = useStore((s) => s.asks);
  const files = useStore((s) => s.files);
  const questions = useMemo(() => {
    const order = new Map(files.map((f, i) => [f.name, i]));
    return asks.toSorted((a, b) => (order.get(a.path) ?? 1e9) - (order.get(b.path) ?? 1e9) || a.start - b.start);
  }, [asks, files]);
  // Opened from the sidebar's questions button: start at them.
  const questionsRef = useRef<HTMLElement>(null);
  const at = useStore((s) => s.reviewAt);
  useEffect(() => {
    if (at !== "questions") return;
    const scrolling = disposableTimeout(() => {
      const el = questionsRef.current;
      // Scroll the list itself: the nearest box around the questions that scrolls.
      let box = el?.parentElement;
      while (box && box.scrollHeight <= box.clientHeight) box = box.parentElement;
      if (el && box) box.scrollTop = el.offsetTop - 12;
      setState({ reviewAt: null });
    }, 50);
    return () => scrolling.dispose();
  }, [at]);
  if (!questions.length) return null;
  return (
    <section ref={questionsRef}>
      <div className="flex h-7 items-center gap-1.5 px-2 text-caption">
        <span className="font-medium text-ink">Your questions</span>
        <Tooltip label="Only you see these: they are never posted">
          <Lock width={12} height={12} className="text-ink-3" />
        </Tooltip>
      </div>
      {questions.map((t) => (
        <AskRow key={t.id} t={t} />
      ))}
    </section>
  );
}

/** Every comment of the review, by file: yours before they are posted, and the pull request's open threads. */
export function CommentsPane() {
  const draftsService = useService(IDraftsService);
  const clipboard = useService(IClipboardService);
  const everyDraft = useStore((s) => s.drafts);
  // A finding you dismissed is folded away in the code: it isn't part of what you are writing.
  const drafts = everyDraft.filter((d) => !d.proposal?.dismissed);
  const files = useStore((s) => s.files);
  const gh = useStore((s) => s.github);
  const pr = gh?.status === "ready" ? gh : null;
  // A sign-in is what is missing (not GitHub failing to answer, or a host nit doesn't read).
  const signedOut = useStore((s) => s.github?.status === "unavailable" && !!s.github.signedOut);
  // What AI proposed isn't a comment of yours until you accept it: counted apart, as the file list does.
  const mine = drafts.filter((d) => !d.proposal).length;
  const threads = useMemo(() => (pr?.threads ?? []).filter((t) => !t.resolved), [pr]);
  const threadsBy = useMemo(() => Map.groupBy(threads, (t) => t.path), [threads]);
  const groups = useMemo(() => {
    const order = new Map(files.map((f, i) => [f.name, i]));
    const byFile = Map.groupBy(drafts, (d) => d.path);
    return [...new Set([...threadsBy.keys(), ...byFile.keys()])]
      .sort((a, b) => (order.get(a) ?? 1e9) - (order.get(b) ?? 1e9))
      .map((path) => ({
        path,
        // One list by line, whoever wrote it: it reads down the file.
        list: [
          ...(byFile.get(path) ?? []).map((draft) => ({ draft, thread: null, line: draft.start })),
          ...(threadsBy.get(path) ?? []).map((thread) => ({ draft: null, thread, line: thread.line ?? 0 })),
        ].toSorted((a, b) => a.line - b.line),
      }));
  }, [drafts, files, threadsBy]);
  // Beside your comments, your conversations with AI: kept for you, never posted.
  const hasQuestions = useStore((s) => s.asks.length > 0);
  const go = (d: Draft) => draftsService.focusDraft(d.id);

  return (
    <>
      <Behind />
      <SidePanelBody className="flex flex-col gap-3 px-1.5 py-2">
        <div className="px-1.5 empty:hidden">
          <CoReviewLine />
        </div>
        {groups.length || hasQuestions ? null : (
          <EmptyList title="No comments yet">
            Press <Kbd k="c" bound /> on a line to start one.
            {pr ? " A review can approve or request changes without any." : null}
          </EmptyList>
        )}
        {groups.map(({ path, list }) => (
          <section key={path}>
            <FileHeading path={path} />
            {list.map((c) =>
              c.draft ? (
                <DraftRow key={c.draft.id} d={c.draft} onOpen={() => go(c.draft)} />
              ) : (
                <ThreadRow key={c.thread.id} t={c.thread} />
              ),
            )}
          </section>
        ))}
        <Questions />
      </SidePanelBody>

      <footer className="flex h-9 shrink-0 items-center gap-1 pr-2 pl-1.5 shadow-hairline-t">
        <IconButton
          label={mine ? "Copy as Markdown" : "Copy as Markdown: no comments yet"}
          size="sm"
          disabled={!mine}
          explained
          onClick={() => copyAll(clipboard)}
          side="top"
        >
          <Copy />
        </IconButton>
        {signedOut ? (
          <Button tone="ghost" size="sm" onClick={() => setState({ settingsOpen: true, settingsSection: "github" })}>
            Sign in to GitHub
          </Button>
        ) : null}
        <span className="ml-auto flex items-center gap-1.5">
          <CoReviewButton />
          <ApplyButton />
        </span>
      </footer>
    </>
  );
}

/** The file a group of comments is in: its name, then the folder for as far as it fits. */
const FileHeading = ({ path }: { path: string }) => (
  <h3 className="flex h-7 items-center gap-1.5 px-2 text-caption" title={path}>
    <span className="shrink-0 font-medium text-ink">{basename(path)}</span>
    <span className="min-w-0 truncate text-ink-3">{dirname(path).replace(/\/$/, "")}</span>
  </h3>
);

/** The line a comment is on, as the diff shows it: a tint for its side, and the code. */
function QuotedLine({ side, text }: { side: Side; text: string }) {
  return (
    <span
      className={`mt-1 block truncate rounded-chip px-1.5 font-mono text-micro/5 text-ink-2 ${side === "additions" ? "bg-green-tint" : "bg-red-tint"}`}
    >
      {text.trim()}
    </span>
  );
}

/** A comment in the list: who and where, the line it is on, then the start of what it says. */
function CommentRow({
  who,
  mark,
  where,
  on,
  children,
  onOpen,
}: {
  who: string;
  /** What is still to happen with it, before the name. */
  mark?: ReactNode;
  where: ReactNode;
  /** The line it is on; none for a comment on the whole file, or when that line is gone. */
  on?: { side: Side; text: string };
  children: ReactNode;
  onOpen: () => void;
}) {
  return (
    <button type="button" onClick={onOpen} className="block w-full rounded-control px-2 py-2 text-left hover:bg-hover">
      <span className="flex h-4.5 items-center gap-1.5 text-caption text-ink-3 tabular-nums">
        {mark}
        <span className="min-w-0 flex-1 truncate text-ink-2">{who}</span>
        {where}
      </span>
      {on?.text.trim() ? <QuotedLine side={on.side} text={on.text} /> : null}
      <span className="mt-1 line-clamp-2 text-body text-ink">{children}</span>
    </button>
  );
}

/** A comment of yours that isn't posted yet, or one AI proposes. */
function DraftRow({ d, onOpen }: { d: Draft; onOpen: () => void }) {
  const { label, rest } = splitLabel(d.body);
  return (
    <CommentRow
      who={d.proposal ? "AI" : "You"}
      mark={
        d.proposal ? (
          <Tooltip label="Proposed by AI: accept it on the card to post it">
            <Sparks width={12} height={12} className="text-accent-ink" />
          </Tooltip>
        ) : (
          <Tooltip label="Pending: it posts with your review">
            <span role="img" aria-label="Pending" className="size-1.5 rounded-full bg-accent-ink" />
          </Tooltip>
        )
      }
      where={
        <>
          {d.suggestion !== null ? (
            <Tooltip label="Suggests a change">
              <EditPencil width={12} height={12} className="text-green" />
            </Tooltip>
          ) : null}
          <span>{where(d)}</span>
        </>
      }
      on={d.anchor.length ? { side: d.side, text: d.anchor.at(-1) ?? "" } : undefined}
      onOpen={onOpen}
    >
      {label ? (
        <span
          className={`mr-1.5 inline-flex h-4.5 items-center rounded-chip px-1.5 align-[1px] text-micro font-medium ${labelTone[label] ?? "bg-selected text-ink-2"}`}
        >
          {label}
        </span>
      ) : null}
      {gist(rest) || (d.suggestion !== null ? "Suggested change" : "Empty comment")}
    </CommentRow>
  );
}

/** An open thread of the pull request. A click goes to its line. */
function ThreadRow({ t }: { t: Thread }) {
  const navigation = useService(INavigationService);
  const text = useStore((s) => {
    const file = t.line !== null && !t.outdated ? s.files.find((f) => f.name === t.path) : undefined;
    return file && t.line !== null ? textOfLines(file, t.side, t.line, t.line) : null;
  });
  const first = t.comments[0];
  if (!first) return null;
  return (
    <CommentRow
      who={first.author}
      on={text === null ? undefined : { side: t.side, text }}
      where={
        <>
          {t.comments.length > 1 ? (
            <span className="flex items-center gap-1">
              <ChatLines width={12} height={12} />
              {t.comments.length}
            </span>
          ) : null}
          <span>{t.line ?? "File"}</span>
        </>
      }
      onOpen={() => {
        navigation.openLocation({ path: t.path, line: t.line ?? 1, side: t.side });
        setState({ focused: t.id });
      }}
    >
      {gist(first.body)}
    </CommentRow>
  );
}

/** One conversation with Claude: the last question, the start of the answer, and where it was asked. */
function AskRow({ t }: { t: AskThread }) {
  const jobs = useService(IJobService);
  const last = t.turns.at(-1);
  return (
    <button
      type="button"
      onClick={() => jobs.reopen(t)}
      className="block w-full rounded-control px-2 py-1 text-left hover:bg-hover"
    >
      <span className="block truncate text-body text-ink">{last?.question}</span>
      <span className="line-clamp-2 text-caption text-ink-3">{gist(last?.answer ?? "")}</span>
      <span className="flex items-center gap-1.5 text-caption text-ink-3 tabular-nums">
        <span className="font-mono">
          {basename(t.path)}:{t.start === t.end ? t.start : `${t.start}–${t.end}`}
        </span>
        {t.turns.length > 1 ? <span>· {t.turns.length} questions</span> : null}
        {t.outdated ? <span className="text-orange">· lines changed since</span> : null}
      </span>
    </button>
  );
}
