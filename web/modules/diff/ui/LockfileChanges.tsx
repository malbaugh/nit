import type { FileDiffMetadata } from "@pierre/diffs";
import type { ReactNode } from "react";
import type { LockfileChanges as Changes } from "~/shared/server/types";
import { Button } from "~/ui/Button";
import { EmptyState } from "~/ui/EmptyState";
import { count } from "~/ui/files";
import { ArrowRight, Stack } from "~/ui/icons";

/** The lockfiles whose packages nit reads (`repo/lockfile.rs` reads the same names). */
const LOCKFILES = new Set([
  "package-lock.json",
  "npm-shrinkwrap.json",
  "pnpm-lock.yaml",
  "yarn.lock",
  "bun.lock",
  "Cargo.lock",
  "go.sum",
]);

export const isLockfile = (path: string) => LOCKFILES.has(path.slice(path.lastIndexOf("/") + 1));

/** How many packages a change added, updated and removed, in words: "3 added · 1 updated". */
export function packageCounts(changes: Changes) {
  return [
    changes.updated.length ? `${count(changes.updated.length)} updated` : "",
    changes.added.length ? `${count(changes.added.length)} added` : "",
    changes.removed.length ? `${count(changes.removed.length)} removed` : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** A lockfile's change as the packages it moves, in place of its lines, which `onShowLines` brings back. */
export function LockfileChanges({
  file,
  changes,
  onShowLines,
}: {
  file: FileDiffMetadata;
  changes: Changes;
  onShowLines: () => void;
}) {
  const showLines = (
    <Button tone="secondary" onClick={onShowLines}>
      Show the lines
    </Button>
  );
  const { added, removed, updated, same } = changes;
  if (!added.length && !removed.length && !updated.length)
    return (
      <EmptyState
        icon={<Stack />}
        title="No package changed"
        body={`All ${count(same)} packages stay at their versions; only the file's other lines changed.`}
        actions={showLines}
      />
    );
  return (
    <section className="h-full min-h-0 scrolls bg-page" data-diff-scroll="" aria-label={`Packages in ${file.name}`}>
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-6 px-6 pt-6 pb-10">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <h2 className="text-title font-medium text-ink">{packageCounts(changes)}</h2>
          {same ? <span className="text-body text-ink-3">{count(same)} unchanged</span> : null}
          <span className="ml-auto">{showLines}</span>
        </div>
        <Section title="Updated" rows={updated.length}>
          {updated.map((p) => (
            <Row key={p.name} name={p.name}>
              {!p.from.length ? (
                <span className="text-ink-3">also</span>
              ) : (
                <>
                  <span className="text-ink-3">{p.from.join(", ")}</span>
                  <ArrowRight width={12} height={12} aria-label="now" className="shrink-0 text-ink-3" />
                </>
              )}
              {p.to.length ? (
                <span className="text-ink">{p.to.join(", ")}</span>
              ) : (
                <span className="text-ink-3">no longer</span>
              )}
            </Row>
          ))}
        </Section>
        <Section title="Added" rows={added.length}>
          {added.map((p) => (
            <Row key={p.name} name={p.name}>
              <span className="text-green-ink">{p.versions.join(", ")}</span>
            </Row>
          ))}
        </Section>
        <Section title="Removed" rows={removed.length}>
          {removed.map((p) => (
            <Row key={p.name} name={p.name}>
              <span className="text-red-ink">{p.versions.join(", ")}</span>
            </Row>
          ))}
        </Section>
      </div>
    </section>
  );
}

function Section({ title, rows, children }: { title: string; rows: number; children: ReactNode }) {
  if (!rows) return null;
  return (
    <section aria-label={title}>
      <h3 className="mb-1 text-caption font-medium text-ink-3">
        {title} <span className="tabular-nums">{count(rows)}</span>
      </h3>
      <ul className="flex flex-col">{children}</ul>
    </section>
  );
}

function Row({ name, children }: { name: string; children: ReactNode }) {
  return (
    <li className="flex min-h-7 items-center gap-3 shadow-hairline-b [content-visibility:auto]">
      <span className="min-w-0 flex-1 truncate font-mono text-body text-ink" title={name}>
        {name}
      </span>
      <span className="flex shrink-0 items-center gap-1.5 font-mono text-caption tabular-nums">{children}</span>
    </li>
  );
}
