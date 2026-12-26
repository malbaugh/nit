import { lazyRouteComponent } from "@tanstack/react-router";
import { Suspense, useState } from "react";
import type { RecentReview } from "~/shared/server/nit";
import { setState, useStore } from "~/shared/state/state";
import { IconButton } from "~/ui/Button";
import { Settings as SettingsIcon } from "~/ui/icons";

/** Settings' code, fetched the first time it opens: a review that never opens it never loads it. */
const Dialog = lazyRouteComponent(() => import("./Settings"), "SettingsDialog");

/** That code now, for a review whose address opens at Settings: it is then drawn at once, with no step between. */
export const loadSettings = () => Dialog.preload?.();

/** The gear in the sidebar footer; ⌘, works from anywhere. */
export function SettingsButton() {
  return (
    <IconButton label="Settings" action="settings" side="top" onClick={() => setState({ settingsOpen: true })}>
      <SettingsIcon />
    </IconButton>
  );
}

/** Settings over a review, loaded as it first opens and kept from then on. */
export function SettingsDialog() {
  const open = useStore((s) => s.settingsOpen);
  const [wanted, setWanted] = useState(open);
  if (open && !wanted) setWanted(true);
  return wanted ? (
    <Suspense fallback={null}>
      <Dialog />
    </Suspense>
  ) : null;
}

/** A repository Settings can show what's its own for: its latest review's id, and its name. */
export type Repository = { value: string; label: string };

/**
 * One entry a repository, newest first as nit remembers its reviews: each repository's latest
 * review, an archived one only when the repository has no other.
 */
export function repositories(reviews: RecentReview[]): Repository[] {
  const seen = new Map<string, Repository>();
  for (const r of [...reviews].sort((a, b) => Number(a.archived) - Number(b.archived))) {
    const name = r.repo ?? r.folder;
    if (!seen.has(name)) seen.set(name, { value: r.id, label: name });
  }
  return [...seen.values()];
}

/**
 * The repository `?repo=` names, as any of its reviews' ids (the menu bar passes the one it
 * shows); else the latest; null before nit has reviewed anything.
 */
export function picked(reviews: RecentReview[], repos: Repository[], wanted?: string): string | null {
  const asked = reviews.find((r) => r.id === wanted);
  const named = asked && repos.find((r) => r.label === (asked.repo ?? asked.folder));
  return named?.value ?? repos[0]?.value ?? null;
}
