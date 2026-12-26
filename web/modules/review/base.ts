import { basename, shortSha } from "~/shared/lib/words";
import type { GitHubState } from "~/shared/server/github";
import type { Bases } from "~/shared/server/nit";
import { readyGitHub, type State } from "~/shared/state/state";

/** The base a folder's uncommitted changes are against: the commit it is on. */
export const UNCOMMITTED = "HEAD";

/** A base as it is named on screen: a full commit by its first characters. */
export const baseName = (base: string) => (/^[0-9a-f]{40}$/.test(base) ? shortSha(base) : base);

/** Where a review goes, in a list: `origin/main`, or that it is what isn't committed. */
export const baseLabel = (base: string) => (base === UNCOMMITTED ? "uncommitted changes" : baseName(base));

/**
 * The pull request's own base, when the review compares with another: where its diff starts isn't
 * where this one does. By commit, not by name: `main` and `origin/main` are often the same one.
 */
export function otherThanPullRequest(s: Pick<State, "github" | "data">): string | null {
  const pr = readyGitHub(s)?.pr;
  return pr?.base && pr.mergeBase && s.data && pr.mergeBase !== s.data.mergeBase ? pr.base : null;
}

export type BaseChoice = { base: string; group: "Suggested" | "Compared before" | "Branches"; note?: string };

/**
 * What a review can be compared with, the likeliest first and each once: its pull request's own
 * base, the default branch, what isn't committed, what this folder was compared with before, and
 * every branch, the latest first.
 */
export function baseChoices(bases: Bases, github: GitHubState | null): BaseChoice[] {
  const pr = bases.pullRequest ?? readyGitHub({ github })?.pr.base;
  const all: BaseChoice[] = [];
  if (pr) all.push({ base: pr, group: "Suggested", note: "the pull request's base" });
  if (bases.default) all.push({ base: bases.default, group: "Suggested", note: "default branch" });
  all.push({ base: UNCOMMITTED, group: "Suggested" });
  for (const base of bases.used) all.push({ base, group: "Compared before" });
  for (const { name, subject } of bases.branches) all.push({ base: name, group: "Branches", note: subject });
  const seen = new Set<string>();
  return all.filter((c) => !seen.has(c.base) && seen.add(c.base));
}

/**
 * The tab's title: which review this is, so several of nit's tabs can be told apart. A pull
 * request is named by its repository on GitHub (its folder is a worktree named after the
 * branch); a branch by the folder it is in.
 */
export function tabTitle(
  data: { repo: string; branch: string; base: string } | null,
  pr: { number: number; title: string; url: string } | null,
): string {
  if (!data) return "nit";
  if (pr) return `#${pr.number} ${pr.title} · ${pr.url.split("/").at(-3)}`;
  return `${data.branch} → ${baseLabel(data.base)} · ${basename(data.repo)}`;
}
