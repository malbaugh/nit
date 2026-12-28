import type { LearnedGroup, RecentOutcomes } from "~/shared/server/nit";

/** How many proposals had an outcome in the last 30 days. */
export function recentTotal(recent: RecentOutcomes): number {
  return recent.accepted + recent.edited + recent.dismissed;
}

/** What percentage of a total `count` is, for the bar of the last 30 days. */
export function share(count: number, total: number): number {
  return total > 0 ? (count / total) * 100 : 0;
}

/**
 * The kinds the page lists, split by whether co-review is told about them yet; both keep the
 * server's order (most dismissed first).
 */
export function splitGroups(groups: LearnedGroup[]): { applied: LearnedGroup[]; learning: LearnedGroup[] } {
  const applied: LearnedGroup[] = [];
  const learning: LearnedGroup[] = [];
  for (const group of groups) {
    (group.told ? applied : learning).push(group);
  }
  return { applied, learning };
}

/** A row's stable key: a finding group is its kind of finding, severity and kind of file. */
export function groupKey(group: LearnedGroup): string {
  return `${group.group.label}|${group.group.severity}|${group.group.fileKind}`;
}

/** Whether the lower-cased Settings search is empty or names something in `parts`. */
export function matchesQuery(query: string, ...parts: Array<string | number | null | undefined>): boolean {
  if (!query) return true;
  return parts
    .filter((part) => part !== null && part !== undefined && part !== "")
    .join(" ")
    .toLowerCase()
    .includes(query);
}

/** Everything a kind's row is found by in Settings search. */
export function groupSearchText(group: LearnedGroup): Array<string | number> {
  return [
    "learned dismissed accepted proposals forget co-review memory kind",
    group.kind,
    group.group.label,
    group.group.severity,
    group.group.fileKind,
    group.told ? "told applied" : "learning not yet",
    `${group.dismissed} dismissed`,
    `${group.wrong} wrong`,
    `${group.accepted} accepted`,
    group.next ?? "",
    group.text,
    ...group.examples.flatMap((example) => [example.text, example.count]),
  ];
}
