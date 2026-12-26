import { AgentService, IAgentService } from "~/modules/ai/agent-service";
import { IJobService, JobService } from "~/modules/ai/job-service";
import { ILicenseService, LicenseService } from "~/modules/ai/license-service";
import { actions } from "~/modules/commands/actions";
import { browserDraftBackups } from "~/modules/comments/draft-saver";
import { DraftsService, IDraftsService } from "~/modules/comments/drafts-service";
import { ISuggestionService, SuggestionService } from "~/modules/comments/suggestion-service";
import { IPluginsService, PluginsService } from "~/modules/plugins/plugins-service";
import { GitHubService, IGitHubService } from "~/modules/pull-request/github-service";
import { browserSummaryStore, IReviewPostService, ReviewPostService } from "~/modules/pull-request/review-post-service";
import { BaseService, IBaseService } from "~/modules/review/base-service";
import { browserLiveEnvironment, ILiveService, LiveService } from "~/modules/review/live-service";
import {
  browserNavigationEnvironment,
  INavigationService,
  NavigationService,
} from "~/modules/review/navigation-service";
import { IReviewService, ReviewService } from "~/modules/review/review-service";
import { IViewedService, ViewedService } from "~/modules/review/viewed-service";
import { HoverService, IHoverService } from "~/modules/symbols/hover-service";
import { ILookupService, LookupService } from "~/modules/symbols/lookup-service";
import { packageOf } from "~/modules/symbols/packages";
import { ITokenLinkService, TokenLinkService } from "~/modules/symbols/token-link-service";
import { ITrivyService, TrivyService } from "~/modules/trivy/trivy-service";
import { IUpdateService, UpdateService } from "~/modules/updates/update-service";
import { onceShown } from "~/shared/lib/event";
import { noop } from "~/shared/lib/lifecycle";
import { api, base } from "~/shared/server/api";
import { configQuery, hoverQuery, identifiersQuery, queryClient } from "~/shared/server/query";
import { questions } from "~/shared/server/questions";
import { ActionRegistry, IActionRegistry } from "~/shared/services/action-registry";
import {
  browserConnectionEnvironment,
  ConnectionService,
  IConnectionService,
} from "~/shared/services/connection-service";
import { editorTheme } from "~/shared/services/editor-themes";
import { browserOldBindingStorage, IKeybindingService, KeybindingService } from "~/shared/services/keybinding-service";
import { browserLayoutEnvironment, ILayoutService, LayoutService } from "~/shared/services/layout-service";
import { ILoginOfferService, LoginOfferService } from "~/shared/services/login-offer-service";
import {
  browserClipboardEnvironment,
  ClipboardService,
  IClipboardService,
  INotificationService,
  NotificationService,
} from "~/shared/services/notification-service";
import { IPreferencesService, PreferencesService } from "~/shared/services/preferences-service";
import { browserThemeEnvironment, IThemeService, type SavedTheme, ThemeService } from "~/shared/services/theme-service";
import { ServiceCollection } from "~/shared/state/service";
import { getState, setState, store } from "~/shared/state/state";

/**
 * Makes the page's services in the order they depend on each other, by hand: each is given the
 * ones it uses. main.tsx owns the result and disposes it before a hot update makes them afresh.
 */
export function createServices(): ServiceCollection {
  const services = new ServiceCollection();

  const notifications = services.set(INotificationService, new NotificationService());
  services.set(IClipboardService, new ClipboardService(notifications, browserClipboardEnvironment()));
  const connection = services.set(IConnectionService, new ConnectionService(store, browserConnectionEnvironment()));
  const loginOffer = services.set(ILoginOfferService, new LoginOfferService(notifications, api));
  const updates = services.set(
    IUpdateService,
    new UpdateService(notifications, { get: getState, set: setState }, queryClient),
  );
  // The saved choice comes with the page (the server writes it into the boot script).
  const savedTheme = (window as { nitTheme?: SavedTheme | null }).nitTheme ?? null;
  const themes = services.set(
    IThemeService,
    new ThemeService(notifications, api.saveTheme, savedTheme, browserThemeEnvironment(editorTheme)),
  );
  const preferences = services.set(
    IPreferencesService,
    new PreferencesService(store, api.savePrefs, notifications, queryClient),
  );
  services.set(ILayoutService, new LayoutService(store, api.saveLayout, queryClient, browserLayoutEnvironment()));

  // Drafts whose save or delete is on its way: the review's reloads leave them as they are.
  const draftsInFlight = { unsaved: new Set<string>(), deleted: new Set<string>() };
  const gitHub = services.set(IGitHubService, new GitHubService(store, api, notifications));
  const review = services.set(
    IReviewService,
    new ReviewService(store, api, queryClient, notifications, preferences, draftsInFlight, gitHub),
  );
  const drafts = services.set(
    IDraftsService,
    new DraftsService(store, api, review, notifications, draftsInFlight, browserDraftBackups()),
  );
  services.set(ISuggestionService, new SuggestionService(store, review, drafts, notifications));
  const viewed = services.set(IViewedService, new ViewedService(store, api.setViewed, notifications, review));
  const navigation = services.set(
    INavigationService,
    new NavigationService(store, review, api, notifications, browserNavigationEnvironment()),
  );
  services.set(ILookupService, new LookupService(store, api, navigation));
  const reviewPost = services.set(
    IReviewPostService,
    new ReviewPostService(
      store,
      api,
      drafts,
      review,
      gitHub,
      notifications,
      browserSummaryStore(`nit:review-summary:${base}`),
      (id) => browserSummaryStore(`nit:review-summary:/r/${id}`),
      () => void loginOffer.offer(),
    ),
  );
  services.set(
    IBaseService,
    new BaseService(store, api, drafts, reviewPost, notifications, (id) => location.assign(`/r/${id}/`)),
  );
  const license = services.set(
    ILicenseService,
    new LicenseService(store, queryClient, (m) => void onceShown(() => notifications.notify(m))),
  );
  const agent = services.set(IAgentService, new AgentService(store, api, notifications, review, license, drafts));
  const jobs = services.set(
    IJobService,
    new JobService(store, api, notifications, review, drafts, navigation, license, preferences),
  );
  const actionRegistry = services.set(IActionRegistry, new ActionRegistry());
  actionRegistry.registerActions(actions);
  const plugins = services.set(IPluginsService, new PluginsService(store, api, actionRegistry));
  const trivy = services.set(ITrivyService, new TrivyService(store, api));
  services.set(
    ILiveService,
    new LiveService(
      store,
      themes,
      preferences,
      updates,
      gitHub,
      queryClient,
      // A pass is the agent's; a job (and its streamed answer) is the job service's.
      {
        catchUp: () => {
          agent.catchUp();
          jobs.catchUp();
        },
        handleEvent: (event) =>
          event.type === "plugin"
            ? plugins.handleEvent(event.run)
            : event.type === "trivy"
              ? trivy.handleEvent(event.scan)
              : (event.type === "job" || event.type === "delta" ? jobs : agent).handleEvent(event),
      },
      browserLiveEnvironment(`ws://${location.host}${base}/api/live`),
      viewed,
      connection,
      drafts,
      questions,
    ),
  );

  const hover = services.set(
    IHoverService,
    new HoverService((at, col) => queryClient.query(hoverQuery(getState().rev, at, col)).catch(() => null)),
  );
  services.set(
    ITokenLinkService,
    new TokenLinkService(
      hover,
      (at) => queryClient.query({ ...identifiersQuery(getState().rev, at), staleTime: "static" }).catch(() => []),
      (element, path, col) => !!packageOf(element, path, col),
    ),
  );
  const keybindings = services.set(
    IKeybindingService,
    new KeybindingService(
      // The settings file as Settings shows it, asked once for both.
      { configListing: () => queryClient.query(configQuery), setConfig: api.setConfig },
      actionRegistry,
      browserOldBindingStorage(),
    ),
  );
  // Your keys are read through a review's server; the Launchpad keeps the defaults.
  if (base) keybindings.loadBindings().catch(noop);
  // Plugins run on a review's server too.
  if (base) plugins.load().catch(noop);
  // Loading starts a scan: a page drawn ahead of a click waits until it's seen.
  if (base) onceShown(() => void trivy.load().catch(noop));
  return services;
}
