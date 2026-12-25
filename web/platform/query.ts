import { experimental_createQueryPersister } from "@tanstack/query-persist-client-core";
import { type DataTag, keepPreviousData, QueryClient, queryOptions, useQuery } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import { runWhenIdle, settledWithin } from "../base/async";
import { type At, api, type Waiting } from "./api";
import { idbStorage } from "./idb";
import { lastSeen } from "./lastSeen";
import { type State, useStore } from "./state";
import type { Draft, ImpactSymbol, Symbol as Sym } from "./types";

/**
 * Server data the page reads, cached by TanStack Query; what a page needs before it draws is
 * loaded by its route (`router.tsx`) into this same cache. Three kinds:
 * - fixed by its key (`FIXED`): a file's text or a hover at one version of the review, whose key
 *   holds that version (`rev`, a hash of the diff). Never stale: a reload that changes the diff
 *   asks under a new key, an unchanged one keeps everything, nothing is cleared by hand.
 * - live (`LIVE`): a sign-in, a saved key, the reviews nit remembers. Asked again whenever a
 *   screen shows it.
 * - everything else: fresh for half a minute, then asked again when you come back to the window.
 * Entries nobody is using are dropped after a few minutes, so big files don't pile up.
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 30_000,
      retry: 1, // nit's server is local: a second failure won't be a fluke
      refetchOnWindowFocus: true, // what's stale is asked again when you come back to the window
    },
  },
});

/** For an answer its key fixes (a version of the review, a file's text): never asked again. */
export const FIXED = { staleTime: Number.POSITIVE_INFINITY } as const;
/** For a live status: asked again whenever a screen shows it, the last answer on screen meanwhile. */
export const LIVE = { staleTime: 0 } as const;

/** How AI runs now, or what is missing (`api.aiRuns`): asked whenever a screen that needs AI shows. */
export const aiRunsQuery = queryOptions({ queryKey: ["ai-runs"], queryFn: api.aiRuns, ...LIVE });

/** The reviews nit remembers and its version, for the Launchpad, the menu bar and Settings' repositories. */
export const launchpadQuery = queryOptions({ queryKey: ["launchpad"], queryFn: api.launchpad, ...LIVE });
/** The files of one of them, for the Launchpad to draw. */
export const reviewMapQuery = (id: string) =>
  queryOptions({ queryKey: ["launchpad", "map", id], queryFn: () => api.reviewMap(id), ...LIVE });

// What the world outside the review says (GitHub, a package registry): the same for every review and
// slow to ask, so it is kept in IndexedDB for a week and read from there by the next page, which
// asks again behind it. Entries past their week are removed when the page is idle.
const ONE_DAY_MS = 24 * 60 * 60 * 1000;
const outsidePersister = experimental_createQueryPersister({
  storage: idbStorage("nit", "queries"),
  maxAge: 7 * ONE_DAY_MS,
  prefix: "nit",
});
if (typeof window !== "undefined") runWhenIdle(() => void outsidePersister.persisterGc());

/**
 * The pull requests that ask for your review. Asked again every minute while its screen is in
 * view, so a new request shows by itself; the server keeps GitHub's answer for half of that. The
 * last answer shows meanwhile, after a reload too: a late one would push the list down.
 */
export const waitingQuery = queryOptions({
  queryKey: ["waiting"],
  queryFn: () => api.waiting(),
  staleTime: 30_000,
  refetchInterval: 60_000,
  persister: outsidePersister.persisterFn,
});

/** The pull requests as just read past what nit keeps: here, and in the browser for the next page. */
export async function setWaiting(found: Waiting) {
  queryClient.setQueryData(waitingQuery.queryKey, found);
  await outsidePersister.persistQueryByKey(waitingQuery.queryKey, queryClient);
}

/** Both sides of a file's text at this version of the review. */
export const fileQuery = (rev: string, path: string, prev?: string) =>
  queryOptions({ queryKey: ["file", rev, path, prev ?? ""], queryFn: () => api.file(path, prev), ...FIXED });

export const fileSizesQuery = (rev: string, path: string, prev?: string) =>
  queryOptions({ queryKey: ["sizes", rev, path, prev ?? ""], queryFn: () => api.fileSizes(path, prev), ...FIXED });

/** Every file of the repository, at one version of the review. */
export const allFilesQuery = (rev: string) =>
  queryOptions({ queryKey: ["all-files", rev], queryFn: () => api.allFiles(), ...FIXED });

/** What this repository has to compare with, or to review. */
export const basesQuery = queryOptions({ queryKey: ["bases"], queryFn: () => api.bases(), ...LIVE });

/**
 * The review's commits, the newest first; with none of its own, the branch's latest. Live: a push
 * moves the branches on them and changes nothing of the review.
 */
export const commitsQuery = (rev: string) =>
  queryOptions({ queryKey: ["commits", rev], queryFn: () => api.commits(), ...LIVE });

/** What one commit changed, as a patch. A commit never changes. */
export const commitPatchQuery = (sha: string) =>
  queryOptions({ queryKey: ["commit-patch", sha], queryFn: () => api.commitPatch(sha), ...FIXED });

/**
 * The commit that last changed each line of a file. A failure means nothing to show, not an
 * error. Not fixed by the review's version: committing what you have changes no line of it.
 */
export const blameQuery = (rev: string, path: string) =>
  queryOptions({ queryKey: ["blame", rev, path], queryFn: () => api.blame(path).catch(() => null) });

/** A file's outline; the old side only when the diff needs it. */
export const symbolsQuery = (rev: string, path: string, prev: string | undefined, withOld: boolean) =>
  queryOptions({
    queryKey: ["symbols", rev, path, prev ?? "", withOld],
    queryFn: () => api.symbols(path, prev, withOld),
    ...FIXED,
  });

/** What changed inside a file's changed lines, by syntax token. A failure means none: the word diff stays. */
export const tokenDiffQuery = (rev: string, path: string) =>
  queryOptions({ queryKey: ["token-diff", rev, path], queryFn: () => api.tokenDiff(path).catch(() => null), ...FIXED });

/**
 * What the change can break. A failure means nothing to show, not an error. Slow on a big change,
 * as the rating is: taking the signal, each is dropped once the review has a newer version.
 */
export const impactQuery = (rev: string) =>
  queryOptions({
    queryKey: ["impact", rev],
    queryFn: ({ signal }) => api.impact(signal).catch(() => null),
    ...FIXED,
    // A language server still reading the project: its exact uses come with a later answer.
    refetchInterval: (q) => (q.state.data?.settled === false ? 3000 : false),
  });

/**
 * How much the change asks of its reviewer, for the review's version and its co-review proposals:
 * both change what it says. A failure means no rating, not an error.
 */
export const ratingQuery = (rev: string, proposals: string) =>
  queryOptions({
    queryKey: ["rating", rev, proposals],
    queryFn: ({ signal }) => api.rating(signal).catch(() => null),
    ...FIXED,
  });

/**
 * How the base stands against the review. A failure means nothing to show, not an error. Not
 * fixed by the review's version: the base moves on its own.
 */
export const mergeQuery = (rev: string) =>
  queryOptions({ queryKey: ["merge", rev], queryFn: ({ signal }) => api.merge(signal).catch(() => null) });

/**
 * What git stopped in and the paths it left unmerged. Asked again every few seconds while an
 * operation is in progress: it moves in the terminal, not here.
 */
export const conflictsQuery = queryOptions({
  queryKey: ["conflicts"],
  queryFn: () => api.conflicts().catch(() => null),
  ...LIVE,
  refetchInterval: (q) => (q.state.data?.operation ? 4000 : false),
});

/** One unmerged path, read again whenever the view opens it. */
export const conflictFileQuery = (path: string) =>
  queryOptions({
    queryKey: ["conflict-file", path],
    queryFn: () => api.conflictFile(path),
    ...LIVE,
    retry: false,
  });

/** A resolved path as staged. Under the list's key: what changes the list can change this too. */
export const stagedFileQuery = (path: string) =>
  queryOptions({
    queryKey: [...conflictsQuery.queryKey, "staged", path],
    queryFn: () => api.stagedFile(path),
    ...LIVE,
    retry: false,
  });

/** The identifiers on one line, for ⌘-hover links. A failure means none, not an error. */
export const identifiersQuery = (rev: string, at: At) =>
  queryOptions({
    queryKey: ["identifiers", rev, at.path, at.side, at.line],
    queryFn: () => api.identifiers(at).catch(() => []),
    ...FIXED,
  });

/**
 * What the language server says about a word, for the hover card. Only an answer is kept:
 * "nothing" may be a server that was busy, starting or had failed, so it is an error here, which
 * isn't kept, and the next rest on the word asks again. Nor is one that warns about the packages:
 * installing them changes nothing in the review, so the next rest asks whether the warning holds.
 */
export const hoverQuery = (rev: string, at: At, col: number) =>
  queryOptions({
    queryKey: ["hover", rev, at.path, at.line, col],
    queryFn: async () => {
      const answer = await api.hover(at, col);
      if (!answer.markdown) throw new Error("No answer yet");
      return { markdown: answer.markdown, packages: answer.packages ?? null };
    },
    staleTime: (q) => (q.state.data?.packages ? 0 : Number.POSITIVE_INFINITY),
    retry: false,
  });

/** A package's card from its registry. A failure isn't kept: the next ask goes out again. */
export const packageQuery = (eco: string, name: string, spec = "") =>
  queryOptions({
    queryKey: ["package", eco, name, spec],
    queryFn: () => api.packageInfo(eco, name, spec),
    staleTime: ONE_DAY_MS,
    gcTime: ONE_DAY_MS,
    retry: false, // the registry said no, or is away: say so now
    persister: outsidePersister.persisterFn,
  });

// Asked of GitHub each time: opening or reloading About never shows an hour-old "Up to date".
/** A release's notes (`api.changes`): they don't change once out. */
export const changesQuery = (version: string | null) =>
  queryOptions({
    queryKey: ["changes", version],
    queryFn: () => api.changes(version),
    staleTime: Number.POSITIVE_INFINITY,
  });

export const aboutQuery = queryOptions({ queryKey: ["about"], queryFn: () => api.about(true), ...LIVE });
/** nit's own update while one runs, for a page with no live connection: asked every two seconds, GitHub not at all. */
export const updateStatusQuery = queryOptions({
  queryKey: ["about", "status"],
  queryFn: () => api.about(),
  ...LIVE,
  refetchInterval: 2000,
  retry: false,
});
export const claudeAuthQuery = queryOptions({
  queryKey: ["auth", "claude"],
  queryFn: api.auth,
  ...LIVE,
});
export const codexAuthQuery = queryOptions({
  queryKey: ["auth", "codex"],
  queryFn: api.codexAuth,
  ...LIVE,
});
export const agentsQuery = queryOptions({
  queryKey: ["agents"],
  queryFn: api.agents,
  ...LIVE,
});
/**
 * What an ACP agent offers, by the agent it was asked of. Asking starts the agent, so the answer
 * is kept for five minutes; "check again" asks anew.
 */
export const agentChoicesQuery = (agent: string, command: string) =>
  queryOptions({
    queryKey: ["agents", "choices", agent, command],
    queryFn: () => api.agentChoices(agent, command),
    staleTime: 5 * 60_000,
  });
/**
 * A source's models, as it lists them now. `asked` is what it is asked with (a key saved, an
 * address): a change of it asks again.
 */
export const modelsQuery = (source: string, asked: string) =>
  queryOptions({
    queryKey: ["ai", "models", source, asked],
    queryFn: () => api.models(source),
    staleTime: 5 * 60_000,
    retry: false,
  });
/** The GitHub account at the host of `repo`'s repository (a review's id; your latest review's when null). */
export const githubAccountQuery = (repo: string | null) =>
  queryOptions({ queryKey: ["github-account", repo ?? ""], queryFn: () => api.githubAccount(repo), ...LIVE });
export const compatibleKeyQuery = queryOptions({
  queryKey: ["compatible-key"],
  queryFn: api.compatibleKey,
  ...LIVE,
});

/** Your commands, and the ones in effect in `review`'s repository (yours alone when null). */
export const commandsQuery = (review: string | null) =>
  queryOptions({ queryKey: ["commands", review ?? ""], queryFn: () => api.commands(review), ...LIVE });

/** The settings file as nit lists it. An older nit has no such list: it isn't asked twice. */
export const configQuery = queryOptions({ queryKey: ["config"], queryFn: api.configListing, retry: false, ...LIVE });

/** How a notification reaches you, asked while it is on screen: you may be allowing it in the system's own settings. */
export const notificationsQuery = queryOptions({
  queryKey: ["notifications"],
  queryFn: api.notifications,
  refetchInterval: 3000,
});

/** What co-review has learned in `review`'s repository. */
export const learnedQuery = (review: string | null) =>
  queryOptions({ queryKey: ["learned", review ?? ""], queryFn: () => api.learned(review), ...LIVE });

/** Every language nit reads, and how the server of each stands; with no repository, nit's own reading alone. */
export const languagesQuery = (review: string | null) =>
  queryOptions({
    queryKey: ["intel-status", review ?? "", "all"],
    queryFn: () => api.intelStatus(undefined, true, review),
    ...LIVE,
  });

/** How long Settings waits for its answers. They take nit milliseconds; GitHub, asked who you are, may not. */
const SETTINGS_MS = 500;

/**
 * What Settings shows from its first draw, for `review`'s repository. It is one long page: an answer
 * that came in after it would move everything below.
 */
export const askForSettings = (review: string | null) =>
  settledWithin(
    [
      queryClient.prefetchQuery(configQuery),
      queryClient.prefetchQuery(aboutQuery),
      queryClient.prefetchQuery(notificationsQuery),
      queryClient.prefetchQuery(commandsQuery(review)),
      queryClient.prefetchQuery(githubAccountQuery(review)),
      queryClient.prefetchQuery(claudeAuthQuery),
      queryClient.prefetchQuery(codexAuthQuery),
      queryClient.prefetchQuery(agentsQuery),
      queryClient.prefetchQuery(languagesQuery(review)),
      ...(review ? [queryClient.prefetchQuery(learnedQuery(review))] : []),
    ],
    SETTINGS_MS,
  );

/** What answers go to definition and hover in a file, and how each server stands. */
export const intelStatusQuery = (path: string | undefined) =>
  queryOptions({ queryKey: ["intel-status", path ?? ""], queryFn: () => api.intelStatus(path), ...LIVE });

export type Outline = { new: Sym[] | null; old: Sym[] | null };
const NONE: Outline = { new: null, old: null };

/**
 * A file's outline, or undefined while it loads. One that can't be read is an empty outline
 * ("No outline for this file"), not a wait that never ends.
 */
export function useOutline(path: string | undefined, prev?: string, withOld = true): Outline | undefined {
  const rev = useStore((s) => s.rev);
  const q = useQuery({ ...symbolsQuery(rev, path ?? "", prev, withOld), enabled: !!path });
  return q.isError ? NONE : q.data;
}

/** The merge, rebase, cherry-pick or revert in progress, asked again when the tree changes. */
export function useConflicts() {
  const rev = useStore((s) => s.rev);
  const stale = useStore((s) => s.stale);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new review version or a changed tree is when to ask again
  useEffect(() => void queryClient.invalidateQueries({ queryKey: conflictsQuery.queryKey }), [rev, stale]);
  return useQuery(conflictsQuery).data ?? undefined;
}

/** The co-review proposals as the rating's key reads them: each, and whether it was dismissed. */
export const proposalsKey = (drafts: readonly Draft[]) =>
  drafts
    .filter((d) => d.proposal)
    .map((d) => `${d.id}${d.proposal?.dismissed ? "-" : ""}`)
    .join();

/**
 * How much the change asks of its reviewer: undefined while it is being worked out, null when it
 * can't be. When the code moves, the last answer stands until the new one is in.
 */
export function useRatingAnswer() {
  const rev = useStore((s) => s.rev);
  const proposals = useStore((s) => proposalsKey(s.drafts));
  return useQuery({ ...ratingQuery(rev, proposals), placeholderData: keepPreviousData }).data;
}

/** The same, for what has nothing to say until it is known. */
export const useRating = () => useRatingAnswer() ?? undefined;

/**
 * Whether the base may still be merged in: not for a pull request that was merged or closed. Not
 * before nit has heard of the pull request either: a warning that then goes away is worse than a
 * late one.
 */
const takesBase = ({ github }: Pick<State, "github">) =>
  !!github && (github.status !== "ready" || github.pr.state === "OPEN");

/** What merging the base in would do; undefined until it is known, and when it won't be merged in. */
export function useMergeCheck() {
  const rev = useStore((s) => s.rev);
  const takes = useStore(takesBase);
  const isLoading = useStore((s) => s.data === null);
  const { data } = useQuery({ ...mergeQuery(rev), enabled: !isLoading, placeholderData: keepPreviousData });
  const merge = (isLoading ? lastSeen?.merge : data) ?? undefined;
  return takes ? merge : undefined;
}

/** The same as `useMergeCheck`, for the file list's marks, which read the store when drawn. */
export const mergeCheck = (s: Pick<State, "github" | "rev">) =>
  takesBase(s) ? (latestAnswer(mergeQuery(s.rev).queryKey) ?? undefined) : undefined;

/** The rating as `useRating` has it, for what is drawn outside React. */
export const ratingNow = (s: Pick<State, "rev" | "drafts">) =>
  latestAnswer(ratingQuery(s.rev, proposalsKey(s.drafts)).queryKey) ?? undefined;

/** The answer to `queryKey` or, until it is in, the last one to the same question of an earlier version. */
function latestAnswer<T>(queryKey: DataTag<string[], T, Error>): T | undefined {
  const now = queryClient.getQueryState<T>(queryKey);
  if (now?.data !== undefined) return now.data;
  return queryClient
    .getQueryCache()
    .findAll({ queryKey: queryKey.slice(0, 1) })
    .toSorted((a, b) => b.state.dataUpdatedAt - a.state.dataUpdatedAt)[0]?.state.data as T | undefined;
}

/** The declarations of `path` that lines outside the change still use, by name. */
export function useImpact(path: string | undefined): Map<string, ImpactSymbol> | undefined {
  const rev = useStore((s) => s.rev);
  const q = useQuery({ ...impactQuery(rev), enabled: !!path });
  return useMemo(() => {
    const here = q.data?.symbols.filter((s) => s.path === path);
    return here?.length ? new Map(here.map((s) => [s.name, s])) : undefined;
  }, [q.data, path]);
}

/** What the review's window shows beside its files, which comes in an answer of its own each. */
export const besideTheFiles = (rev: string, drafts: readonly Draft[]) => [
  ratingQuery(rev, proposalsKey(drafts)),
  mergeQuery(rev),
  commitsQuery(rev),
];
