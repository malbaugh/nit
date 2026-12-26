import { Toast } from "@base-ui/react/toast";
import { HotkeysProvider } from "@tanstack/react-hotkeys";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { createRoot, type Root } from "react-dom/client";
import { onceShown } from "~/shared/lib/event";
import { DisposableStore, noop, toDisposable } from "~/shared/lib/lifecycle";
import { aboutQuery, launchpadQuery, waitingQuery } from "~/shared/server/query";
import { Connection } from "./app/Connection";
import { createServices } from "./app/services";
import { Toasts } from "./app/Toasts";
import { IDraftsService } from "./modules/comments/drafts-service";
import { IGitHubService } from "./modules/pull-request/github-service";
import { postable } from "./modules/pull-request/review-post-service";
import { ReportPanel } from "./modules/report/ui/ReportPanel";
import { INavigationService } from "./modules/review/navigation-service";
import { IReviewService } from "./modules/review/review-service";
import { WhatsNew } from "./modules/updates/ui/WhatsNew";
import { IUpdateService } from "./modules/updates/update-service";
import { createPages } from "./router";
import { disposableInterval, settledWithin } from "./shared/lib/async";
import { onDom } from "./shared/lib/event";
import { api, base, onDidNotReach } from "./shared/server/api";
import { commitsQuery, mergeQuery, queryClient } from "./shared/server/query";
import { IConnectionService } from "./shared/services/connection-service";
import { ownerAvatar } from "./shared/services/host-links";
import { KeybindingsProvider } from "./shared/services/keybinding-service";
import { INotificationService } from "./shared/services/notification-service";
import { IThemeService } from "./shared/services/theme-service";
import { panelInAddress, placeInAddress, rememberSeen } from "./shared/state/last-seen";
import { ServicesProvider } from "./shared/state/service";
import { getState, type State, store, subscribeToStore } from "./shared/state/state";
import { followFocus, followHand } from "./ui/focus";
import { IconContext } from "./ui/icons";
import { TooltipProvider } from "./ui/Tooltip";

/** An icon beside text is 14px; one alone in a button is 16 (IconButton). Even sizes only: see tokens.css. */
const ICONS = { size: 14 };
/** How long the first draw waits for what it is better drawn with. */
const FIRST_DRAW_MS = 300;
/** A second failed load this soon after a reload is something else: don't reload again. */
const RELOAD_GUARD_MS = 10_000;

/** The names and counts of the review, for the next load of it. */
function rememberReview() {
  const s = getState();
  // Drawn ahead of a click that never came: you weren't here to leave.
  if (!s.data || document.prerendering) return;
  const commits = queryClient.getQueryData(commitsQuery(s.rev).queryKey);
  rememberSeen({
    branch: s.data.branch,
    base: s.data.base,
    files: s.files.length,
    commits: commits?.own ? commits.commits.length : null,
    pending: s.drafts.filter(postable).length,
    merge: queryClient.getQueryData(mergeQuery(s.rev).queryKey) ?? null,
    github: s.github?.status === "ready" ? s.github : null,
  });
}

// This file can run twice in one page (a hot update after files move under the dev server). A
// second root would mount a second app beside the first, every shortcut registered twice: render
// into the one already there. What the last run started (its services, its listeners) ends first.
const container = document.getElementById("root") as HTMLElement & {
  root?: Root;
  pageLifetime?: DisposableStore;
};
container.pageLifetime?.dispose();
const pageLifetime = new DisposableStore();
container.pageLifetime = pageLifetime;
const services = pageLifetime.add(createServices());
pageLifetime.add(followFocus());
pageLifetime.add(followHand());

// A rebuilt or updated nit replaces the page's code files. A page from before then asks for one
// that's gone (opening the pull request, say) and showed "Something went wrong". Load the new
// page instead, once: a second failure right after is something else.
pageLifetime.add(
  onDom(window, "vite:preloadError", (event) => {
    const last = Number(sessionStorage.getItem("nit-reloaded") ?? 0);
    if (Date.now() - last < RELOAD_GUARD_MS) return;
    event.preventDefault();
    sessionStorage.setItem("nit-reloaded", String(Date.now()));
    location.reload();
  }),
);

// nit's server notifies you on your device only while no nit page is the window in front: this
// one says when it is, and again every half minute while it stays there (the server forgets a
// page that went quiet).
const sayFocus = () => void api.focus(document.hasFocus());
pageLifetime.add(onDom(window, "focus", sayFocus));
pageLifetime.add(onDom(window, "blur", sayFocus));
pageLifetime.add(
  disposableInterval(() => {
    if (document.hasFocus()) sayFocus();
  }, 30_000),
);
pageLifetime.add(onceShown(sayFocus));

// A page says when nit's server is gone, and reads it again when it is back. A page that showed
// nothing for want of it loads again.
const connection = services.get(IConnectionService);
pageLifetime.add(onDidNotReach(() => connection.lost()));
pageLifetime.add(
  connection.onDidReturn(() => {
    if (document.querySelector("[data-unreachable]")) return location.reload();
    for (const { queryKey } of [launchpadQuery, waitingQuery, aboutQuery])
      void queryClient.invalidateQueries({ queryKey });
  }),
);

// ?debug exposes the store for poking at state from the console.
if (new URLSearchParams(location.search).has("debug"))
  Object.assign(window, {
    nit: store,
    nitNav: services.get(INavigationService),
    nitThemes: services.get(IThemeService).controller,
    nitToasts: services.get(INotificationService),
    nitUpdates: services.get(IUpdateService),
  });

// A review's address with ?settings (an older menu bar panel's gear) goes to Settings, for its repository.
if (base && new URLSearchParams(location.search).has("settings"))
  location.replace(`/settings?repo=${base.slice("/r/".length)}`);

// The settings screen's code size, for Pierre's shadow roots (style.css reads --code-size).
// Colour vision and less motion are marks on the page, as nit's boot script (theme-boot.js) set them.
const systemMotion = matchMedia("(prefers-reduced-motion: reduce)");
const applyLook = () => {
  const { fontSize, colorVision, reduceMotion } = getState().prefs;
  const root = document.documentElement;
  root.style.setProperty("--code-size", `${fontSize}px`);
  root.dataset.vision = colorVision;
  root.dataset.motion = reduceMotion || systemMotion.matches ? "less" : "full";
};
applyLook();
pageLifetime.add(toDisposable(subscribeToStore(applyLook)));
pageLifetime.add(onDom(systemMotion, "change", applyLook));

/**
 * Loads what colours code. Every page waits for it with its own code, as for Markdown's parser
 * (router.tsx): the first block drawn, in a comment, an answer or a hover, is never plain first.
 */
const codeColoured = async () => {
  const { darkThemeName: dark, lightThemeName: light } = services.get(IThemeService).controller.getState();
  await (await import("./modules/diff/ui/Code")).loadHighlighting({ dark, light });
};

/** Resolves when a pull request can be drawn at once, its owner's picture too. */
const descriptionDrawn = async (github: State["github"]) => {
  if (github?.status !== "ready") return;
  const picture = new Image();
  picture.src = ownerAvatar(github.pr.url) ?? "";
  await picture.decode().catch(noop);
};

// A review is asked for while the page's own code is still on its way: the two come in together. The
// URL says where you were, so a reload or a shared link opens there.
if (base) {
  const navigation = services.get(INavigationService);
  const pullRequest = services
    .get(IGitHubService)
    .loadPullRequest()
    .then(() => descriptionDrawn(getState().github));
  void services
    .get(IReviewService)
    // The pull request you last saw is on screen already, so there is nothing to wait for.
    .loadReview({ at: placeInAddress(), ...(getState().github ? {} : { beside: pullRequest }) })
    .then(() => navigation.applyUrl())
    .then(() => pageLifetime.add(onceShown(() => void services.get(IDraftsService).restoreBackups())));
  // What the window shows as you leave it is what a reload starts from (last-seen.ts).
  pageLifetime.add(onDom(window, "pagehide", rememberReview));
}

const router = createPages({ queryClient });

// The page's first code and data, then the page: until then index.html's own frame stays.
await Promise.all([
  router.load(),
  // Not loaded, code shows plain: the page is drawn all the same.
  codeColoured().catch(noop),
  // The owner's picture, which a review's first draw would otherwise get a frame or two late.
  settledWithin(base && panelInAddress() !== "settings" ? [descriptionDrawn(getState().github)] : [], FIRST_DRAW_MS),
]);
container.root ??= createRoot(container);
container.root.render(
  // A key a component handled itself (and prevented) is never also a shortcut.
  <ServicesProvider services={services}>
    <KeybindingsProvider>
      <HotkeysProvider defaultOptions={{ hotkey: { ignoreDefaultPrevented: true } }}>
        <QueryClientProvider client={queryClient}>
          <IconContext.Provider value={ICONS}>
            <TooltipProvider>
              <Toast.Provider toastManager={services.get(INotificationService).toastManager} limit={3}>
                <RouterProvider router={router} />
                <Connection />
                <Toasts />
                <WhatsNew />
                <ReportPanel />
              </Toast.Provider>
            </TooltipProvider>
          </IconContext.Provider>
        </QueryClientProvider>
      </HotkeysProvider>
    </KeybindingsProvider>
  </ServicesProvider>,
);
