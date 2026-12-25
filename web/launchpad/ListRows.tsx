import { Fragment, memo, type ReactNode } from "react";
import type { RecentReview, WaitingPullRequest } from "../platform/api";
import { LEVEL, levelLine, NO_RISKS_WHY, riskChip, riskLine } from "../review/rating";
import { Disclosure } from "../ui/Disclosure";
import { Archive, ChatBubble, IconContext, SidebarExpand, Undo } from "../ui/icons";
import { Spinner } from "../ui/Spinner";
import { count } from "../ui/size";
import { Tooltip } from "../ui/Tooltip";
import { Waiting } from "../ui/Working";
import { against, branchOf, type Entry, REVIEWED, short } from "./entries";
import { ReadMark } from "./ReadMark";
import { ago, RUNNING } from "./rows";

/**
 * The list is a table whose columns every row shares: what it is, whose, what to look closely at,
 * how large and when. A narrower window gives up the middle ones first.
 */
const ROW =
  "flex h-9 w-full items-center gap-4 rounded-control px-2.5 text-left text-caption text-ink-3 outline-none data-[active=true]:bg-hover data-[shown=true]:bg-selected focus-visible:shadow-focus-field";
const REPO = "w-32 shrink-0 truncate @max-2xl/list:hidden";
const LOOK = "w-40 shrink-0 truncate @max-4xl/list:hidden";
const SIZE = "w-20 shrink-0 truncate text-right tabular-nums @max-3xl/list:hidden";
const WHEN = "w-10 shrink-0 text-right tabular-nums";

type RowState = {
  /** The row Enter opens: the one you pointed at or moved to last. */
  active: boolean;
  /** The preview shows this one. */
  shown: boolean;
  onPoint: () => void;
  onPreview: () => void;
};

/** Moves only: a list that scrolls under a still pointer picks nothing. */
const pointed = (state: RowState) => ({
  "data-active": state.active,
  "data-shown": state.shown,
  onMouseMove: state.active ? undefined : state.onPoint,
  onFocus: state.onPoint,
});

/** What to look closely at in it, in as few words as the status bar has for it. Only a risk is coloured. */
function Look({ review }: { review: RecentReview | undefined }) {
  const rating = review?.rating;
  if (!rating?.total) return <span className={LOOK} />;
  const { risks } = rating;
  return (
    <Tooltip label={[levelLine(rating), ...(risks.length ? risks.map(riskLine) : [NO_RISKS_WHY])].join("\n")}>
      <span className={`${LOOK} ${risks.length ? "text-orange-ink" : ""}`}>
        {risks.length ? risks.map(riskChip).join(", ") : LEVEL[rating.level]}
      </span>
    </Tooltip>
  );
}

/** How many files there are, and how many of them you viewed once you started. */
function size(progress: RecentReview["progress"] | undefined) {
  if (!progress) return "";
  const { viewed, files } = progress;
  if (!files) return "No changes";
  return viewed && viewed < files
    ? `${count(viewed)}/${count(files)} files`
    : `${count(files)} ${files === 1 ? "file" : "files"}`;
}

function Columns({ review, when }: { review: RecentReview | undefined; when: number }) {
  return (
    <>
      <Look review={review} />
      <span className={SIZE}>{size(review?.progress)}</span>
      {/* The time gives way to the row's buttons on the one you point at. */}
      <span className={`${WHEN} group-has-focus-visible/row:opacity-0 group-hover/row:opacity-0`}>{ago(when)}</span>
    </>
  );
}

/** The comments you wrote in it and haven't posted. Beside its title: few rows have any, and a column for them is a hole in the rest. */
function Drafts({ n }: { n: number }) {
  if (!n) return null;
  return (
    <span
      title={`${n} unposted ${n === 1 ? "comment" : "comments"}`}
      className="flex shrink-0 items-center gap-1 self-center text-ink-2 tabular-nums"
    >
      <ChatBubble width={14} height={14} />
      {n}
      <span className="sr-only">unposted</span>
    </span>
  );
}

function RowButton({
  label,
  keys,
  onClick,
  children,
}: {
  label: string;
  keys: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip label={label} keys={keys}>
      <button
        type="button"
        aria-label={label}
        onClick={onClick}
        // The list keeps the focus, so the keys still act on the row and not on this button.
        onMouseDown={(e) => e.preventDefault()}
        className="flex size-6 items-center justify-center rounded-control text-ink-3 hover:bg-hover hover:text-ink"
      >
        <IconContext.Provider value={{ size: 16 }}>{children}</IconContext.Provider>
      </button>
    </Tooltip>
  );
}

/** A row and, over its end while you point at it, what else you can do with it. */
function Shell({ state, buttons, children }: { state: RowState; buttons?: ReactNode; children: ReactNode }) {
  return (
    <div className="group/row relative">
      {children}
      <span className="absolute inset-y-0 right-1.5 flex items-center opacity-0 group-has-focus-visible/row:opacity-100 group-hover/row:opacity-100">
        {buttons}
        <RowButton label={state.shown ? "Close the preview" : "Preview"} keys="Space" onClick={state.onPreview}>
          <SidebarExpand mirrored />
        </RowButton>
      </span>
    </div>
  );
}

/** What it is, then the few facts that tell it from the next: the title keeps its width before they do. */
const Title = ({
  isDim = false,
  facts,
  drafts = 0,
  children,
}: {
  isDim?: boolean;
  facts: ReactNode[];
  drafts?: number;
  children: ReactNode;
}) => (
  <span className="flex min-w-0 flex-1 items-baseline gap-2">
    <span className={`min-w-0 truncate text-body ${isDim ? "text-ink-2" : "text-ink"}`}>{children}</span>
    <span className="min-w-0 shrink-[99] truncate tabular-nums empty:hidden">
      {facts.filter(Boolean).map((fact, i) => (
        <Fragment key={String(fact)}>
          {i ? " · " : null}
          {fact}
        </Fragment>
      ))}
    </span>
    <Drafts n={drafts} />
  </span>
);

/** The mark a row starts with while its pull request is checked out. */
const OpeningMark = () => (
  <span className="flex size-4 shrink-0 items-center justify-center">
    <Spinner />
  </span>
);

function ReviewRow({
  r,
  state,
  opening,
  onOpen,
  onArchive,
}: {
  r: RecentReview;
  state: RowState;
  opening: boolean;
  onOpen: () => void;
  onArchive: () => void;
}) {
  return (
    <Shell
      state={state}
      buttons={
        <RowButton label={r.archived ? "Bring back" : "Archive"} keys="e" onClick={onArchive}>
          {r.archived ? <Undo /> : <Archive />}
        </RowButton>
      }
    >
      <a
        href={`/r/${r.id}/`}
        data-row
        {...pointed(state)}
        aria-busy={opening || undefined}
        onClick={(e) => {
          if (!r.reopen) return;
          e.preventDefault();
          onOpen();
        }}
        className={ROW}
      >
        {opening ? <OpeningMark /> : <ReadMark progress={r.progress} />}
        <Title isDim={r.archived} facts={[r.pr ? `#${r.pr}` : null, against(r.base)]} drafts={r.drafts}>
          {r.title ?? r.branch}
        </Title>
        {r.running ? <Waiting className="shrink-0">{RUNNING[r.running]}</Waiting> : null}
        <span title={short(r.root)} className={REPO}>
          {r.repo ?? r.folder}
        </span>
        <Columns review={r} when={r.openedAt} />
      </a>
    </Shell>
  );
}

/** The older reviews of the branch above it, folded: how many, and the way to them. */
function OlderRow({ n, open, onToggle }: { n: number; open: boolean; onToggle: () => void }) {
  return (
    // On the rows' beat, but only its words light up: it isn't a review, and the one above it may be lit.
    <div className="flex h-9 items-center pl-8.5">
      <button
        type="button"
        aria-expanded={open}
        onClick={onToggle}
        className="flex h-6 items-center gap-1.5 rounded-control px-2 text-caption text-ink-3 hover:bg-hover hover:text-ink-2 active:scale-97"
      >
        {n} older
        <Disclosure open={open} />
      </button>
    </div>
  );
}

function WaitingRow({
  pr,
  review,
  state,
  opening,
  onOpen,
}: {
  pr: WaitingPullRequest;
  /** The review already open for it. */
  review: RecentReview | undefined;
  state: RowState;
  opening: boolean;
  onOpen: () => void;
}) {
  return (
    <Shell state={state}>
      <button
        type="button"
        {...pointed(state)}
        data-row
        aria-busy={opening || undefined}
        onClick={onOpen}
        className={ROW}
      >
        {opening ? <OpeningMark /> : <ReadMark progress={review?.progress ?? null} />}
        <Title
          drafts={review?.drafts}
          facts={[
            `#${pr.number}`,
            pr.author,
            pr.draft ? "draft" : null,
            pr.yourReview ? (REVIEWED[pr.yourReview] ?? "you reviewed") : null,
          ]}
        >
          {pr.title}
        </Title>
        <span className={REPO}>{pr.repo}</span>
        <Columns review={review} when={Date.parse(pr.updatedAt)} />
      </button>
    </Shell>
  );
}

/**
 * One of the list's rows, whichever it is. The pointer crosses many rows a second: only the one it
 * left and the one it is on are drawn again, so what a row is given stays the same between draws.
 */
export const EntryRow = memo(function EntryRow({
  e,
  review,
  active,
  shown,
  opening,
  unfolded,
  onPoint,
  onPreview,
  onArchive,
  onOpen,
  onToggleOlder,
}: {
  e: Entry;
  /** The review already open for a pull request. */
  review: RecentReview | undefined;
  active: boolean;
  shown: boolean;
  opening: boolean;
  /** Its branch's older reviews are listed under it. */
  unfolded: boolean;
  onPoint: (key: string) => void;
  onPreview: (e: Entry) => void;
  onArchive: (e: Entry) => void;
  onOpen: (e: Entry) => void;
  onToggleOlder: (branch: string) => void;
}) {
  const state = { active, shown, onPoint: () => onPoint(e.key), onPreview: () => onPreview(e) };
  if (e.kind !== "review")
    return <WaitingRow pr={e.pr} review={review} state={state} opening={opening} onOpen={() => onOpen(e)} />;
  return (
    <>
      <ReviewRow r={e.review} state={state} opening={opening} onOpen={() => onOpen(e)} onArchive={() => onArchive(e)} />
      {e.older ? <OlderRow n={e.older} open={unfolded} onToggle={() => onToggleOlder(branchOf(e.review))} /> : null}
    </>
  );
});

/** The pull requests waiting for you, or the reviews open now, under a strip that stays while they pass. */
export function Group({
  title,
  count: total,
  isWhole = false,
  children,
}: {
  title: string;
  count: number;
  /** It is all the list shows, so the list's own title says what it is. */
  isWhole?: boolean;
  children: ReactNode;
}) {
  if (isWhole) return <section className="px-2 pt-1">{children}</section>;
  return (
    <section className="px-2">
      {/* The page's colour behind the strip: rows pass under it, not beside it. With the room above and
          below, the strip is as tall as a row, so the whole list keeps one beat. */}
      <div className="sticky top-0 z-10 bg-page py-1">
        <div className="flex h-7 items-center gap-2 rounded-control bg-canvas px-2.5 text-caption text-ink-3">
          <h2 className="shrink-0 font-medium text-ink">{title}</h2>
          <span className="shrink-0 tabular-nums">{total}</span>
        </div>
      </div>
      {children}
    </section>
  );
}
