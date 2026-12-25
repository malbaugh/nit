import { Menu } from "@base-ui/react/menu";
import { useProGate } from "../ai/ProChip";
import { IJobService } from "../platform/jobService";
import { isAiLockedIn } from "../platform/licenseService";
import { INavigationService } from "../platform/navigationService";
import { useRating } from "../platform/query";
import { useStore } from "../platform/state";
import type { Rating, RatingRisk } from "../platform/types";
import { useService } from "../platform/useService";
import { EXPLAINED_OFF, usePending } from "../ui/Button";
import { Sparks } from "../ui/icons";
import { MENU_ITEM, POPUP } from "../ui/Menu";
import { Spinner } from "../ui/Spinner";
import { statusItem } from "../ui/statusItem";
import { Tooltip } from "../ui/Tooltip";
import {
  areasLine,
  BARS,
  LEVEL,
  levelLabel,
  NO_RISKS_WHY,
  parts,
  readLine,
  riskChip,
  riskLine,
  riskWhy,
} from "./rating";

/**
 * A review's rating (`server/rating.rs`): a ring of four arcs filled to the effort level, green
 * when nit found no risk and orange when it found one. The breakdown under it says why: the share
 * of the change that needs reading, then each risk, which opens where it is.
 */

/** An arc of the ring's circle, from one angle to another, in degrees from twelve o'clock. */
function arc(size: number, stroke: number, from: number, to: number) {
  const r = (size - stroke) / 2;
  const at = (deg: number) => {
    const rad = ((deg - 90) * Math.PI) / 180;
    return `${(size / 2 + r * Math.cos(rad)).toFixed(2)} ${(size / 2 + r * Math.sin(rad)).toFixed(2)}`;
  };
  return `M${at(from)} A${r} ${r} 0 0 1 ${at(to)}`;
}

/**
 * The ring. Its gaps keep it apart from the viewed-files ring beside it in the header; a small
 * ring needs wider ones to show them.
 */
export function Ring({ rating, size = 14 }: { rating: Rating; size?: number }) {
  const large = size > 20;
  const stroke = large ? 5 : 2;
  const gap = large ? 12 : 30;
  const tone = rating.risks.length ? "var(--orange)" : "var(--green)";
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true" className="shrink-0">
      {[0, 1, 2, 3].map((i) => (
        <path
          key={i}
          d={arc(size, stroke, i * 90 + gap / 2, (i + 1) * 90 - gap / 2)}
          fill="none"
          stroke={i < BARS[rating.level] ? tone : "var(--line-strong)"}
          strokeWidth={stroke}
          strokeLinecap="round"
        />
      ))}
    </svg>
  );
}

/**
 * The ring and its word, as a row or a header shows them. `wordFrom` hides the word until its
 * container is wide enough: the review's header keeps its counts whole first.
 */
export function Level({ rating, wordFrom = "" }: { rating: Rating; wordFrom?: string }) {
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-caption text-ink-2">
      <Ring rating={rating} />
      <span className={wordFrom}>{LEVEL[rating.level]}</span>
    </span>
  );
}

const SHADE: Record<string, string> = {
  read: "bg-ink-2",
  tests: "bg-ink-3",
  docs: "bg-ink-3",
  reformatted: "bg-line-strong",
  generated: "bg-line",
};

/** The change by what it asks: code to read first, what needs no reading last. */
export function ShareBar({ rating }: { rating: Rating }) {
  const shown = parts(rating);
  if (!shown.length) return null;
  const said = shown.map((p) => `${p.label} ${p.lines.toLocaleString("en")}`).join(" · ");
  return (
    <div>
      <Tooltip label={said}>
        <div role="img" aria-label={said} className="flex h-1.5 gap-px">
          {shown.map((p) => (
            <span key={p.key} className={`h-full min-w-0.5 ${SHADE[p.key]}`} style={{ flexGrow: p.lines }} />
          ))}
        </div>
      </Tooltip>
    </div>
  );
}

/** Where a risk is: the declaration, the migration's file, or the finding's lines. */
export const placeOf = (r: RatingRisk) =>
  r.kind === "found"
    ? { path: r.path, line: r.line, side: r.side }
    : { path: r.path, line: r.kind === "backdated" ? 1 : r.line };

/**
 * Asking AI for what the counts can't see: a co-review with the hidden-risks focus, whose checked
 * findings join the risks here. Only on click, since it spends the reviewer's AI.
 */
function useLookForRisks() {
  const jobs = useService(IJobService);
  const gate = useProGate();
  const locked = useStore(isAiLockedIn);
  const running = useStore((s) => s.job?.state === "running" || s.agent?.state === "running");
  const looked = useStore((s) => s.data?.coreview?.lens === "risks");
  const label = running
    ? "AI is working on this review"
    : `${looked ? "Look again for hidden risks" : "Look for hidden risks"}${locked ? " · nit Pro" : ""}`;
  const why = running
    ? "When it's done, you can ask for this. What a co-review finds joins the risks here."
    : "A co-review that looks only for what these counts can't see: changed behaviour behind the same signature, permissions, money and time, work running at once. What it finds is checked against the code and proposed as comments.";
  return { label, why, running, look: () => gate(() => jobs.coreview("risks")) };
}

const DOT = "mt-[7px] size-1.5 shrink-0 rounded-full";

/** What a change with no risk says in place of its risks, so green never stands unexplained. */
function NoRisks() {
  return (
    <Tooltip label={NO_RISKS_WHY}>
      <li className="flex gap-2 py-1 text-body text-green-ink">
        <span className={`${DOT} bg-green`} />
        <span>No risks found</span>
      </li>
    </Tooltip>
  );
}

/** The size of the change in words: the lines to read, and the areas when there are several. */
function SizeLines({ rating }: { rating: Rating }) {
  const areas = areasLine(rating.areas);
  const setAside = rating.total - rating.read;
  return (
    <>
      <li className="flex gap-2 py-1 text-body text-ink-2">
        <span className={`${DOT} bg-ink-2`} />
        <span>
          {readLine(rating)}
          {setAside > 0 && rating.read > 0 ? (
            <span className="text-ink-3"> of {rating.total.toLocaleString("en")} changed</span>
          ) : null}
        </span>
      </li>
      {areas ? (
        <li className="flex gap-2 py-1 text-body text-ink-2">
          <span className={`${DOT} bg-line-strong`} />
          <span>{areas}</span>
        </li>
      ) : null}
    </>
  );
}

/** The large ring with the level as a number, then the level: the top of the breakdown. */
function Head({ rating }: { rating: Rating }) {
  return (
    <div className="flex items-center gap-3.5">
      <div className="relative shrink-0">
        <Ring rating={rating} size={56} />
        <span className="absolute inset-0 flex items-center justify-center tabular-nums">
          <span className="text-display font-semibold text-ink">{BARS[rating.level]}</span>
          <span className="mt-1.5 text-caption text-ink-3">/4</span>
        </span>
      </div>
      <div className="min-w-0">
        <h3 className="text-caption text-ink-3">Review effort</h3>
        <div className="text-display font-semibold text-ink">{LEVEL[rating.level]}</div>
      </div>
    </div>
  );
}

/**
 * The level in the review's header. It opens the breakdown, whose risks open where they are;
 * the arrow keys move between them. `wide` says the level and the risks in words, on a row of
 * its own; a risk tints it.
 */
export function RatingButton() {
  const navigation = useService(INavigationService);
  const rating = useRating();
  const look = useLookForRisks();
  const isEmpty = useStore((s) => s.files.length === 0);
  if (!rating || isEmpty) return null;
  const said = rating.risks.length ? rating.risks.map(riskChip).join(", ") : readLine(rating);
  const trigger = (
    <Tooltip label={levelLabel(rating)} side="top">
      <Menu.Trigger aria-label={levelLabel(rating)} className={statusItem()}>
        <Ring rating={rating} size={12} />
        <span className="shrink-0">{LEVEL[rating.level]}</span>
        <span
          className={`max-w-56 truncate @max-2xl/status:hidden ${rating.risks.length ? "text-orange-ink" : "text-ink-3"}`}
        >
          {said}
        </span>
      </Menu.Trigger>
    </Tooltip>
  );
  return (
    <Menu.Root>
      {trigger}
      <Menu.Portal>
        <Menu.Positioner className="z-50 outline-none" side="top" sideOffset={6} align="start">
          <Menu.Popup className={`${POPUP} w-[340px] p-1`}>
            <div className="px-2.5 pt-2 pb-2.5">
              <Head rating={rating} />
              <div className="mt-3">
                <ShareBar rating={rating} />
              </div>
              <ul className="mt-1.5">
                <SizeLines rating={rating} />
                {rating.risks.length ? null : <NoRisks />}
              </ul>
            </div>
            {rating.risks.length ? <div className="mx-1 mb-1 h-px bg-line" /> : null}
            {rating.risks.map((r) => (
              <Tooltip key={r.kind} label={riskWhy(r)} side="top">
                <Menu.Item
                  className={`${MENU_ITEM} h-auto min-h-7 items-start py-1`}
                  onClick={() => navigation.openLocation(placeOf(r))}
                >
                  <span className={`${DOT} bg-orange`} />
                  <span className="min-w-0 flex-1">
                    <span className="block text-caption font-medium text-orange-ink">{riskChip(r)}</span>
                    {riskLine(r)}
                  </span>
                  <span className="shrink-0 text-caption text-ink-3">Open</span>
                </Menu.Item>
              </Tooltip>
            ))}
            <div className="mx-1 my-1 h-px bg-line" />
            <Tooltip label={look.why} side="top">
              <Menu.Item className={`${MENU_ITEM} text-ink-2`} disabled={look.running} onClick={look.look}>
                {look.running ? <Spinner /> : <Sparks width={14} height={14} />}
                {look.label}
              </Menu.Item>
            </Tooltip>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** Asks AI for the risks that counting can't find. Off while it works, yet in reach of the pointer: its tooltip says when. */
export function LookForRisks() {
  const look = useLookForRisks();
  const [asking, ask] = usePending(look.look);
  return (
    <Tooltip label={look.why}>
      <button
        type="button"
        aria-disabled={look.running || undefined}
        aria-busy={asking || undefined}
        onClick={look.running ? undefined : ask}
        className={`-mr-1.5 flex h-6 items-center gap-1.5 rounded-control px-1.5 text-caption text-ink-3 ${
          look.running ? EXPLAINED_OFF : "hover:bg-hover hover:text-ink"
        }`}
      >
        {look.running || asking ? <Spinner /> : <Sparks width={14} height={14} />}
        {look.label}
      </button>
    </Tooltip>
  );
}
