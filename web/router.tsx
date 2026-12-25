import { createRootRoute, createRoute, createRouter, lazyRouteComponent, Outlet } from "@tanstack/react-router";
import { Stopped } from "./app/Stopped";
import { settledWithin } from "./base/async";
import { loadWords } from "./conversation/words";
import { isQueue, type Place } from "./launchpad/entries";
import { isUnreachable, reasonOf } from "./platform/errors";
import { askForSettings, launchpadQuery, queryClient, waitingQuery } from "./platform/query";
import { picked, repositories } from "./settings/repositories";
import { loadSettings } from "./settings/SettingsEntry";
import { AllReviews, EmptyState, Reload } from "./ui/EmptyState";
import { Search, WarningCircle } from "./ui/icons";

/**
 * nit's pages, each loaded when it's opened. Moving between the Launchpad and Settings stays in
 * the page; a review is a page of its own (`/r/<id>/`): its address sets where its API is and its
 * navigation keeps its own history (`navigationService.ts`), so a link to it loads the document.
 */
const root = createRootRoute({ component: Outlet, loader: loadWords });

/** How long the Launchpad's first draw waits for GitHub. */
const WAITING_MS = 500;

const launchpad = createRoute({
  getParentRoute: () => root,
  path: "/",
  // What the list is narrowed to, so Back, Forward and a reload keep it.
  validateSearch: (search: Record<string, unknown>): Place =>
    isQueue(search.show) ? { show: search.show } : typeof search.repo === "string" ? { repo: search.repo } : {},
  loader: async () => {
    // Over your reviews in the list, so the page is drawn with them: the last answer at once, a
    // first one if GitHub gives it soon enough. After that they come in on their own.
    const waiting = settledWithin([queryClient.prefetchQuery(waitingQuery)], WAITING_MS);
    await queryClient.ensureQueryData(launchpadQuery);
    await waiting;
  },
  component: lazyRouteComponent(() => import("./launchpad/Launchpad"), "Launchpad"),
});

/**
 * Settings: nit's own, so it opens with no review. What one repository decides is shown for the
 * one in `?repo=` (a review's id), else the latest reviewed (`settings/repositories.ts`). Its
 * page is `?page=`, so each one is an entry in history.
 */
export const settings = createRoute({
  getParentRoute: () => root,
  path: "/settings",
  validateSearch: (search: Record<string, unknown>): { repo?: string; page?: string } => ({
    ...(typeof search.repo === "string" ? { repo: search.repo } : {}),
    ...(typeof search.page === "string" ? { page: search.page } : {}),
  }),
  loaderDeps: ({ search }) => ({ repo: search.repo }),
  loader: async ({ deps }) => {
    const { reviews } = await queryClient.ensureQueryData(launchpadQuery);
    const repos = repositories(reviews);
    const repo = picked(reviews, repos, deps.repo);
    // Every page's answers before Settings shows, so none arrives late.
    await askForSettings(repo);
    return { repos, repo };
  },
  component: lazyRouteComponent(() => import("./settings/SettingsPage"), "SettingsPage"),
});

/** A link to a pull request (`nit://github.com/acme/shop/pull/7`): opens its review. */
const pull = createRoute({
  getParentRoute: () => root,
  path: "/$host/$owner/$repo/pull/$number",
  component: lazyRouteComponent(() => import("./launchpad/OpenPull"), "OpenPull"),
});

/**
 * A review. Its first draw is of the place in its address: `state.ts` opens the panel named there, the
 * review itself comes in under it (`main.tsx`), and what Settings needs is loaded here. Once, as the
 * page opens: from then on the address follows what you do, and Settings asks for its own.
 */
const review = createRoute({
  getParentRoute: () => root,
  path: "/r/$id",
  validateSearch: (search: Record<string, unknown>): Record<string, unknown> & { panel?: unknown } => search,
  loader: async ({ params, location }) => {
    if ((location.search as { panel?: unknown }).panel !== "settings") return;
    await Promise.all([loadSettings(), askForSettings(params.id)]);
  },
  staleTime: Number.POSITIVE_INFINITY,
  component: lazyRouteComponent(() => import("./app/App"), "App"),
});

export const router = createRouter({
  routeTree: root.addChildren([launchpad, settings, pull, review]),
  trailingSlash: "preserve",
  defaultNotFoundComponent: () => (
    <EmptyState
      icon={<Search />}
      title="Nothing here"
      body="nit has no page at this address."
      actions={<AllReviews tone="primary" />}
    />
  ),
  // A page whose code didn't load (nit stopped, or restarting), or one that broke: two things to do about.
  defaultErrorComponent: ({ error }) =>
    isUnreachable(error) ? (
      <Stopped />
    ) : (
      <EmptyState
        icon={<WarningCircle />}
        title="Something broke on this page"
        body={`Your comments are saved. (${reasonOf(error)})`}
        actions={
          <>
            <Reload />
            <AllReviews />
          </>
        }
      />
    ),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
