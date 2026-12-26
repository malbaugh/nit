import { useQuery } from "@tanstack/react-query";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import { learnedQuery, queryClient } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button } from "~/ui/Button";
import { Card, RepoPicker, Row, Section, useSettingsRepo } from "../../controls/layout";

/** A switch nit didn't save, in a toast that offers to try again. */
export const useSwitchNotSaved = () => {
  const notifications = useService(INotificationService);
  return (label: string, on: boolean, error: unknown, again: () => void) =>
    notifications.error(`Couldn't turn ${on ? "on" : "off"} “${label}”`, { why: reasonOf(error), again });
};

/** What co-review has learned from the proposals dismissed in this repository, and a way to forget it. */
export function Learned() {
  const { review } = useSettingsRepo();
  const q = useQuery({ ...learnedQuery(review), enabled: !!review });
  const learned = q.data;
  const notifications = useService(INotificationService);
  // The button shows it is working while this runs.
  const forget = async () => {
    try {
      await api.clearLearned(review);
      queryClient.setQueryData(learnedQuery(review).queryKey, { lines: [], count: 0 });
    } catch (e) {
      notifications.error("Couldn't forget what co-review learned", { why: reasonOf(e), again: () => void forget() });
    }
  };
  // Learned in one repository: nothing to show before nit has reviewed one.
  if (!review) return null;
  return (
    <Section
      title="What co-review has learned"
      about="From the proposals you dismissed in this repository. It stays on this machine"
      action={<RepoPicker />}
    >
      <Card>
        <Row
          label="Dismissed proposals"
          meta={learned?.count ? String(learned.count) : undefined}
          doc={
            learned?.count
              ? undefined
              : "Nothing yet. When you dismiss proposed comments, co-review learns to raise fewer like them, here on this machine."
          }
          find="learned dismissed proposals forget co-review memory"
        >
          {learned?.count ? (
            <Button tone="ghost" size="sm" className="-mr-1.5" onClick={() => forget()}>
              Forget
            </Button>
          ) : null}
        </Row>
        {learned?.lines.length ? (
          <ul className="flex flex-col gap-0.5 pb-3">
            {learned.lines.map((line) => (
              <li key={line} title={line} className="truncate text-caption text-ink-2">
                {line}
              </li>
            ))}
          </ul>
        ) : null}
      </Card>
    </Section>
  );
}
