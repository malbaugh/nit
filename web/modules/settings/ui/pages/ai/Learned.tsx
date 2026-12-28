import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import type { FindingGroup, LearnedGroup, RecentOutcomes } from "~/shared/server/nit";
import { learnedQuery, queryClient } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button } from "~/ui/Button";
import { Chip } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";
import { Card, RepoPicker, Row, Section, useSettingsRepo } from "../../controls/layout";

/**
 * What co-review has learned from what you did with its proposals in this repository: the groups
 * of findings you kept dismissing, which of them it is told about, and the words it is told. Each
 * can be forgotten, or all of it.
 */
export function Learned() {
  const { review } = useSettingsRepo();
  const q = useQuery({ ...learnedQuery(review), enabled: !!review });
  const learned = q.data;
  const notifications = useService(INotificationService);
  const [showTold, setShowTold] = useState(false);
  // The button shows it is working while this runs.
  const forget = async (group: FindingGroup | null = null) => {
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
  // Learned in one repository: nothing to show before nit has reviewed one.
  if (!review) return null;
  const recent = learned ? lately(learned.recent) : "";
  return (
    <Section
      title="What co-review has learned"
      about="From what you did with its proposals in this repository. It stays on this machine"
      action={<RepoPicker />}
    >
      <Card>
        <Row
          label="Dismissed proposals"
          meta={learned?.dismissed ? String(learned.dismissed) : undefined}
          doc={
            recent ||
            "Nothing yet. When you accept or dismiss proposed comments, co-review learns what to raise fewer of, here on this machine."
          }
          find="learned dismissed accepted proposals forget co-review memory"
        >
          {learned?.dismissed || recent ? (
            <Button tone="ghost" size="sm" className="-mr-1.5" onClick={() => forget()}>
              Forget
            </Button>
          ) : null}
        </Row>
        {learned?.groups.length ? (
          <ul className="flex flex-col gap-1.5 pb-3">
            {learned.groups.map((g) => (
              <GroupLine key={`${g.group.label}|${g.group.severity}|${g.group.fileKind}`} group={g} forget={forget} />
            ))}
          </ul>
        ) : null}
        {learned?.prompt ? (
          <Row
            label="What co-review is told"
            doc="Added to every co-review of this repository, word for word"
            find="prompt told co-review instructions"
          >
            <Button
              tone="ghost"
              size="sm"
              className="-mr-1.5"
              aria-expanded={showTold}
              onClick={() => setShowTold((s) => !s)}
            >
              {showTold ? "Hide" : "Show"}
            </Button>
          </Row>
        ) : null}
        {showTold && learned?.prompt ? (
          <pre className="mb-3 max-h-64 scrolls rounded-control bg-inset p-2.5 font-mono text-caption whitespace-pre-wrap text-ink-2">
            {learned.prompt}
          </pre>
        ) : null}
      </Card>
    </Section>
  );
}

/** One group of findings you dismissed: what it is, whether co-review is told, and a way to forget it. */
function GroupLine({ group, forget }: { group: LearnedGroup; forget: (g: FindingGroup) => Promise<void> }) {
  return (
    <li className="flex items-start gap-2 text-caption text-ink-2">
      <span className="min-w-0 flex-1 text-pretty">{group.text}</span>
      {group.told ? (
        <Tooltip label="Co-review is told about these" side="top">
          <Chip tone="accent">Told</Chip>
        </Tooltip>
      ) : (
        <Tooltip
          label="Co-review is told once two are dismissed as wrong, or three in all, and more are dismissed than accepted"
          side="top"
        >
          <Chip>Not yet</Chip>
        </Tooltip>
      )}
      <Button tone="ghost" size="sm" className="-my-0.5 -mr-1.5" onClick={() => forget(group.group)}>
        Forget
      </Button>
    </li>
  );
}

/** What became of the proposals of the last 30 days, in a line; empty when nothing did. */
export function lately({ accepted, edited, dismissed, wrong }: RecentOutcomes): string {
  const said = [
    accepted ? `${accepted} accepted as written` : "",
    edited ? `${edited} edited` : "",
    dismissed ? `${dismissed} dismissed${wrong ? `, ${wrong} as wrong` : ""}` : "",
  ].filter(Boolean);
  return said.length ? `Last 30 days: ${said.join(" · ")}` : "";
}
