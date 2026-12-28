import { useQuery } from "@tanstack/react-query";
import { use, useState } from "react";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import type { FindingGroup, Learned as LearnedData, LearnedGroup } from "~/shared/server/nit";
import { learnedQuery, queryClient } from "~/shared/server/query";
import { IClipboardService, INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button, IconButton } from "~/ui/Button";
import { Copy, InfoCircle, MagicWand, Quote, Trash } from "~/ui/icons";
import { Chip, Disclosure, Skeleton } from "~/ui/marks";
import { useConfirm } from "~/ui/use-work";
import { Find, Section, useSettingsRepo } from "../../controls/layout";
import { groupKey, groupSearchText, matchesQuery, recentTotal, share, splitGroups } from "./model";

type Forget = (group: FindingGroup | null) => Promise<void>;

/** What co-review has learned in the repository chosen above. */
export function Learned() {
  const { review } = useSettingsRepo();
  const q = useQuery({ ...learnedQuery(review), enabled: !!review });
  const notifications = useService(INotificationService);
  const [showPrompt, setShowPrompt] = useState(false);
  // The button shows it is working while this runs.
  const forget: Forget = async (group = null) => {
    try {
      await api.forgetLearned(review, group);
      await queryClient.invalidateQueries({ queryKey: learnedQuery(review).queryKey });
    } catch (e) {
      notifications.error("Couldn't forget what co-review learned", {
        why: reasonOf(e),
        again: () => void forget(group),
      });
    }
  };
  if (!review) return <NothingLearned review={null} />;
  if (q.isError) return <LearnedError onRetry={() => void q.refetch()} />;
  if (!q.data) return <LearnedLoading />;
  const learned = q.data;
  const { applied, learning } = splitGroups(learned.groups);
  const hasOutcomes = recentTotal(learned.recent) > 0;
  const hasLearned = learned.groups.length > 0 || learned.dismissed > 0 || learned.prompt.length > 0;
  if (!hasLearned && !hasOutcomes) return <NothingLearned review={review} />;
  return (
    <>
      <Section
        title="What co-review has learned"
        about="From what you did with its proposals in this repository. It stays on this machine."
      >
        <div className="flex flex-col gap-2">
          <OutcomeSummary learned={learned} applied={applied.length} learning={learning.length} forget={forget} />
          {applied.length ? (
            <KindSection
              title="Applied to co-review"
              about="Co-review is told about these in every review of this repository."
              groups={applied}
              forget={forget}
            />
          ) : null}
          {learning.length ? (
            <KindSection
              title="Still learning"
              about="Not used until there is more evidence."
              groups={learning}
              forget={forget}
            />
          ) : null}
        </div>
      </Section>
      <PromptSection learned={learned} show={showPrompt} onToggle={() => setShowPrompt((shown) => !shown)} />
    </>
  );
}

/** The last 30 days at a glance, and the way to forget everything learned here. */
function OutcomeSummary({
  learned,
  applied,
  learning,
  forget,
}: {
  learned: LearnedData;
  applied: number;
  learning: number;
  forget: Forget;
}) {
  const query = use(Find);
  const { recent } = learned;
  const total = recentTotal(recent);
  const canForget = learned.dismissed > 0 || learned.groups.length > 0 || total > 0;
  if (
    !matchesQuery(
      query,
      "learned dismissed accepted edited wrong proposals forget co-review memory last 30 days outcomes",
      recent.accepted,
      recent.edited,
      recent.dismissed,
      recent.wrong,
      applied,
      learning,
    )
  )
    return null;
  const wrong = recent.wrong ? `, ${recent.wrong} marked wrong` : "";
  return (
    <div data-row className="rounded-card bg-surface px-4 py-3.5 inset-ring inset-ring-line-soft">
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
        <div className="min-w-0 flex-1">
          <h4 className="text-body font-semibold text-ink">Last 30 days</h4>
          <p className="mt-0.5 text-caption text-ink-3">What became of co-review's proposals.</p>
        </div>
        {canForget ? (
          <ConfirmButton
            label="Forget all"
            confirm="Forget everything?"
            ariaLabel="Forget everything co-review learned for this repository"
            className="-mr-1.5"
            onConfirm={() => forget(null)}
          />
        ) : null}
      </div>
      <div className="mt-3 grid grid-cols-1 gap-3 @[480px]/page:grid-cols-3">
        <Stat
          value={recent.accepted + recent.edited}
          label="Accepted"
          detail={
            recent.edited
              ? `${recent.accepted} as written · ${recent.edited} edited`
              : recent.accepted
                ? "as written"
                : "none yet"
          }
        />
        <Stat
          value={recent.dismissed}
          label="Dismissed"
          detail={
            recent.dismissed && recent.wrong
              ? `${recent.wrong} marked wrong`
              : recent.dismissed
                ? "none marked wrong"
                : "none yet"
          }
        />
        <Stat
          value={applied}
          label="Applied to co-review"
          detail={learning ? `${learning} still learning` : learned.groups.length ? "all learned kinds" : "none yet"}
        />
      </div>
      {total > 0 ? (
        <>
          <div
            role="img"
            aria-label={`Last 30 days: ${recent.accepted} accepted as written, ${recent.edited} edited, ${recent.dismissed} dismissed${wrong}`}
            className="mt-3 flex h-1.5 gap-px overflow-hidden rounded-full bg-inset"
          >
            {recent.accepted ? (
              <span className="block bg-green" style={{ width: `${share(recent.accepted, total)}%` }} />
            ) : null}
            {recent.edited ? (
              <span className="block bg-accent" style={{ width: `${share(recent.edited, total)}%` }} />
            ) : null}
            {recent.dismissed ? (
              <span className="block bg-line-strong" style={{ width: `${share(recent.dismissed, total)}%` }} />
            ) : null}
          </div>
          <div className="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-caption text-ink-3">
            {recent.accepted ? <Legend className="bg-green" label={`${recent.accepted} accepted as written`} /> : null}
            {recent.edited ? <Legend className="bg-accent" label={`${recent.edited} edited`} /> : null}
            {recent.dismissed ? (
              <Legend className="bg-line-strong" label={`${recent.dismissed} dismissed${wrong}`} />
            ) : null}
          </div>
        </>
      ) : (
        <p className="mt-3 text-caption text-ink-3">No proposals were accepted or dismissed in the last 30 days.</p>
      )}
    </div>
  );
}

function Stat({ value, label, detail }: { value: number; label: string; detail: string }) {
  return (
    <div className="flex min-w-0 flex-col">
      <span className="text-title font-semibold tabular-nums text-ink">{value}</span>
      <span className="text-caption font-medium text-ink-2">{label}</span>
      <span className="text-micro text-pretty text-ink-3">{detail}</span>
    </div>
  );
}

const Legend = ({ className, label }: { className: string; label: string }) => (
  <span className="inline-flex items-center gap-1.5">
    <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${className}`} />
    {label}
  </span>
);

/** One set of learned kinds: applied to co-review, or still gathering evidence. */
function KindSection({
  title,
  about,
  groups,
  forget,
}: {
  title: string;
  about: string;
  groups: LearnedGroup[];
  forget: Forget;
}) {
  const query = use(Find);
  const shown = groups.filter((group) => matchesQuery(query, ...groupSearchText(group)));
  if (!shown.length) return null;
  return (
    <section className="mt-2 first:mt-0">
      <header className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5 pb-2">
        <h4 className="text-body font-semibold text-ink">{title}</h4>
        <span className="font-mono text-micro text-ink-3 tabular-nums">{groups.length}</span>
        <span className="text-caption text-pretty text-ink-3">{about}</span>
      </header>
      <ul className="flex flex-col gap-2">
        {shown.map((group) => (
          <LearnedKind key={groupKey(group)} group={group} forget={forget} />
        ))}
      </ul>
    </section>
  );
}

function LearnedKind({ group, forget }: { group: LearnedGroup; forget: Forget }) {
  const kind = group.kind || "Finding";
  const fileKind = group.group.fileKind;
  const important = group.group.severity === "important";
  const where = fileKind ? `${kind} in ${fileKind}` : kind;
  return (
    <li data-row className="rounded-card bg-surface px-4 py-3.5 inset-ring inset-ring-line-soft">
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-body font-medium text-ink">{kind}</span>
            <Chip tone={important ? "orange" : "neutral"}>{important ? "Important" : "Minor"}</Chip>
            {fileKind ? <Chip mono>{fileKind}</Chip> : null}
            <Chip tone={group.told ? "accent" : "neutral"} className="ml-auto">
              {group.told ? "Told" : "Learning"}
            </Chip>
          </div>
          <p className="mt-1.5 text-caption text-ink-2 tabular-nums">
            {group.dismissed} dismissed · {group.wrong} marked wrong · {group.accepted} accepted
          </p>
          {group.next ? (
            <p className="mt-1.5 flex items-start gap-1.5 text-caption text-ink-3">
              <InfoCircle width={12} height={12} className="mt-0.5 shrink-0" aria-hidden />
              <span>{group.next}</span>
            </p>
          ) : null}
        </div>
        <ConfirmButton
          label="Forget"
          confirm="Forget?"
          ariaLabel={`Forget what co-review learned about ${where}`}
          className="-mr-1.5"
          onConfirm={() => forget(group.group)}
        />
      </div>
      {group.examples.length ? (
        <ul className="mt-3 flex flex-col gap-1">
          {group.examples.map((example) => (
            <li
              key={example.text}
              className="flex items-start gap-2 rounded-control bg-inset px-2.5 py-1.5 text-caption text-ink-2"
            >
              <Quote width={12} height={12} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
              <span className="min-w-0 flex-1 text-pretty">{example.text}</span>
              {example.count > 1 ? (
                <Chip mono className="shrink-0">
                  {example.count}×
                </Chip>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
    </li>
  );
}

/** The exact instructions added to every co-review of this repository, shown on request. */
function PromptSection({ learned, show, onToggle }: { learned: LearnedData; show: boolean; onToggle: () => void }) {
  const query = use(Find);
  const clipboard = useService(IClipboardService);
  const { prompt } = learned;
  const search = prompt
    ? "what co-review is told instructions prompt exact words xml raise-fewer check-harder dismissed-before"
    : "what co-review is told prompt instructions nothing sent yet";
  if (!matchesQuery(query, search, prompt)) return null;
  return (
    <Section title="What co-review is told" about="Added to every co-review of this repository, word for word.">
      {prompt ? (
        <div data-row className="rounded-card bg-surface inset-ring inset-ring-line-soft">
          <div className="flex flex-wrap items-center gap-2 px-4 py-3">
            <div className="min-w-0 flex-1">
              <p className="text-body font-medium text-ink">Instructions for co-review</p>
              <p className="text-caption text-ink-3">Only the kinds marked Told are included.</p>
            </div>
            <Button tone="ghost" size="sm" aria-expanded={show} onClick={onToggle}>
              <Disclosure open={show} />
              {show ? "Hide" : "Show"} instructions
            </Button>
            <IconButton
              label="Copy co-review instructions"
              size="sm"
              side="top"
              onClick={() => clipboard.copy(prompt, "the co-review instructions")}
            >
              <Copy width={14} height={14} />
            </IconButton>
          </div>
          {show ? (
            <pre className="mx-4 mb-3 max-h-64 scrolls rounded-control bg-inset p-3 font-mono text-caption whitespace-pre-wrap text-ink-2">
              {prompt}
            </pre>
          ) : null}
        </div>
      ) : (
        <div data-row className="rounded-card bg-surface px-4 py-3.5 inset-ring inset-ring-line-soft">
          <p className="text-body font-medium text-ink">Nothing is sent yet</p>
          <p className="mt-0.5 text-caption text-pretty text-ink-3">
            Once co-review is told about a kind of finding here, the exact words sent with every co-review will be
            shown.
          </p>
        </div>
      )}
    </Section>
  );
}

/** A destructive button that asks for a second click before it does anything. */
function ConfirmButton({
  label,
  confirm,
  ariaLabel,
  className = "",
  onConfirm,
}: {
  label: string;
  confirm: string;
  ariaLabel: string;
  className?: string;
  onConfirm: () => Promise<void>;
}) {
  const asking = useConfirm({ isBrief: true });
  return (
    <Button
      size="sm"
      tone={asking.isAsking ? "secondary" : "ghost"}
      className={`${asking.isAsking ? "text-red-ink" : ""} ${className}`}
      aria-label={asking.isAsking ? `${ariaLabel}? Click again to confirm` : ariaLabel}
      onClick={() => asking.press(onConfirm)}
      onBlur={asking.leave}
    >
      <Trash width={14} height={14} />
      {asking.isAsking ? confirm : label}
    </Button>
  );
}

function NothingLearned({ review }: { review: string | null }) {
  const query = use(Find);
  if (!matchesQuery(query, "learned dismissed accepted proposals forget co-review memory nothing yet")) return null;
  return (
    <Section
      title="What co-review has learned"
      about="From what you did with its proposals in this repository. It stays on this machine."
    >
      <div
        data-row
        className="flex flex-col items-center rounded-card bg-surface px-6 py-10 text-center inset-ring inset-ring-line-soft"
      >
        <MagicWand width={28} height={28} className="text-ink-3" aria-hidden />
        <h4 className="mt-3 text-body font-medium text-ink">
          {review ? "Nothing learned yet" : "Choose a repository"}
        </h4>
        <p className="mt-1 max-w-sm text-caption text-pretty text-ink-3">
          {review
            ? "When you accept or dismiss co-review's proposals, it learns which kinds of findings to raise less of here. It stays on this machine."
            : "Open a review in a repository to see what co-review has learned there."}
        </p>
      </div>
    </Section>
  );
}

function LearnedLoading() {
  const query = use(Find);
  if (!matchesQuery(query, "learned dismissed proposals co-review memory")) return null;
  return (
    <Section title="What co-review has learned">
      <div data-row className="rounded-card bg-surface px-4 py-4 inset-ring inset-ring-line-soft">
        <Skeleton className="h-3 w-28" />
        <div className="mt-3 grid grid-cols-1 gap-3 @[480px]/page:grid-cols-3">
          <Skeleton className="h-10 w-24" />
          <Skeleton className="h-10 w-24" />
          <Skeleton className="h-10 w-24" />
        </div>
      </div>
    </Section>
  );
}

function LearnedError({ onRetry }: { onRetry: () => void }) {
  return (
    <Section title="What co-review has learned">
      <div
        data-row
        className="flex flex-wrap items-center gap-3 rounded-card bg-surface px-4 py-3.5 inset-ring inset-ring-line-soft"
      >
        <p className="min-w-0 flex-1 text-caption text-ink-2">
          Couldn't read what co-review has learned for this repository.
        </p>
        <Button size="sm" onClick={onRetry}>
          Try again
        </Button>
      </div>
    </Section>
  );
}
