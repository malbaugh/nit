import type { QueryClient } from "@tanstack/react-query";
import { createActor, createCallbackLogic, type EventObject, setup, types } from "xstate";
import type { IDraftsService } from "~/modules/comments/drafts-service";
import type { IGitHubService } from "~/modules/pull-request/github-service";
import type { IUpdateService } from "~/modules/updates/update-service";
import { Emitter, type Event, onDom } from "~/shared/lib/event";
import { Disposable, DisposableStore, type IDisposable, noop, toDisposable } from "~/shared/lib/lifecycle";
import { configQuery, conflictsQuery } from "~/shared/server/query";
import type { Answer, Questions } from "~/shared/server/questions";
import type { AgentEvent } from "~/shared/server/types";
import type { IConnectionService } from "~/shared/services/connection-service";
import { showInBrowser } from "~/shared/services/notification-service";
import type { IPreferencesService } from "~/shared/services/preferences-service";
import type { IThemeService } from "~/shared/services/theme-service";
import { createServiceId, type IStore } from "~/shared/state/service";
import type { State } from "~/shared/state/state";
import { afterChange } from "./live";
import type { IViewedService } from "./viewed-service";

/** The store's field this service owns: what changed underneath the review since it loaded. */
export type LiveSlice = Pick<State, "stale" | "data">;

/**
 * The page's live connection to its nit (one WebSocket): settings saved elsewhere, updates, the
 * pull request, the code changing underneath, and the agent's events. It reconnects on its own.
 */
export interface ILiveService {
  /** Opens the connection; disposing the result closes it for good. */
  connect(): IDisposable;
  /**
   * The code changed just before you came back, and the news of it only just after: the reload
   * coming back asks for may have read the code without it.
   */
  readonly onDidMissChange: Event<void>;
}

export const ILiveService = createServiceId<ILiveService>("liveService");

/** The agent's side of the stream, which isn't a service yet (ai/agent.ts). */
export type AgentEventHandler = {
  /** The connection is (back) up: pick the run's state up again, so nothing said while away is missed. */
  catchUp(): void;
  handleEvent(event: AgentEvent): void;
};

/** What the service needs from the browser, so a test can give its own. */
export type LiveEnvironment = {
  openSocket(): Pick<WebSocket, "send" | "close" | "readyState"> &
    Partial<Pick<WebSocket, "onopen" | "onmessage" | "onclose">>;
  /** Where visibility changes are heard (the document), and whether the page is hidden now. */
  visibility: EventTarget & { readonly hidden: boolean };
};

export const browserLiveEnvironment = (url: string): LiveEnvironment => ({
  openSocket: () => new WebSocket(url),
  visibility: document,
});

const SOCKET_OPEN = 1;
/** How long after you come back a change still counts as one you made before. */
const JUST_BACK_MS = 3000;

export class LiveService extends Disposable implements ILiveService {
  private readonly _onDidMissChange = this._register(new Emitter<void>());
  readonly onDidMissChange = this._onDidMissChange.event;
  private _cameBackAt = Number.NEGATIVE_INFINITY;

  constructor(
    private readonly _state: IStore<LiveSlice>,
    private readonly _themes: Pick<IThemeService, "applySharedTheme">,
    private readonly _preferences: Pick<IPreferencesService, "applySharedPreferences">,
    private readonly _updates: IUpdateService,
    private readonly _gitHub: Pick<IGitHubService, "applyLiveUpdate">,
    private readonly _queryClient: Pick<QueryClient, "invalidateQueries">,
    private readonly _agent: AgentEventHandler,
    private readonly _environment: LiveEnvironment,
    private readonly _viewed?: Pick<IViewedService, "applyMarks" | "sayRefused">,
    private readonly _connection?: Pick<IConnectionService, "lost">,
    private readonly _drafts?: Pick<IDraftsService, "addArrived" | "tellWriting">,
    private readonly _questions?: Pick<Questions, "connect" | "receive">,
  ) {
    super();
  }

  connect(): IDisposable {
    const { visibility } = this._environment;
    const connection = new DisposableStore();
    connection.add(
      onDom(visibility, "visibilitychange", () => {
        if (!visibility.hidden) this._cameBackAt = performance.now();
      }),
    );
    const live = createActor(
      liveMachine.provide({
        actors: {
          socket: createCallbackLogic<EventObject, undefined, LiveSocket>(({ sendBack }) => this._open(sendBack)),
        },
      }),
    ).start();
    connection.add(toDisposable(() => live.stop()));
    return this._register(connection);
  }

  /** Opens a socket and gives what goes on it; the result closes it. */
  private _open(say: (event: LiveSocket) => void) {
    const { visibility } = this._environment;
    const socket = this._environment.openSocket();
    const whileOpen = new DisposableStore();
    const send = (said: unknown) => socket.send(JSON.stringify(said));
    // nit watches the pull request and the working tree only while a page of the review is seen.
    const sayVisible = () => {
      if (socket.readyState === SOCKET_OPEN) send({ visible: !visibility.hidden });
    };
    socket.onopen = () => {
      say({ type: "OPENED" });
      if (this._questions) whileOpen.add(this._questions.connect(send));
      if (this._drafts) whileOpen.add(this._drafts.tellWriting((ids) => send({ writing: ids })));
      whileOpen.add(onDom(visibility, "visibilitychange", sayVisible));
      sayVisible();
      this._agent.catchUp();
    };
    socket.onmessage = (message) => {
      const said = JSON.parse(message.data as string) as AgentEvent | Answer;
      if (said.type === "answer") this._questions?.receive(said);
      else this._handleEvent(said);
    };
    socket.onclose = () => {
      this._connection?.lost();
      say({ type: "CLOSED" });
    };
    return () => {
      socket.onclose = null;
      whileOpen.dispose();
      socket.close();
    };
  }

  private _handleEvent(event: AgentEvent) {
    // Settings saved in another tab or another repo's nit (they're shared by every nit).
    if (event.type === "settings") {
      this._themes.applySharedTheme(event.theme);
      return this._preferences.applySharedPreferences(event.prefs);
    }
    // The file changed (an edit by hand, a problem in it): whatever lists it reads it again.
    if (event.type === "config") return void this._queryClient.invalidateQueries({ queryKey: configQuery.queryKey });
    // git stopped on conflicts in the checkout, or was done with them.
    if (event.type === "conflicts")
      return void this._queryClient.invalidateQueries({ queryKey: conflictsQuery.queryKey });
    if (event.type === "hello") return this._updates.handleHello(event.build);
    if (event.type === "update") return this._updates.handleUpdateFound(event);
    if (event.type === "update-progress") return this._updates.handleProgress(event);
    if (event.type === "update-failed") return this._updates.handleFailure(event.reason);
    if (event.type === "notify") return showInBrowser(event);
    // What changed underneath the review: a marker for the code, the conversation in place.
    if (event.type === "stale") {
      const { type: _, ...change } = event;
      this._state.set((s) => ({ stale: afterChange(s.stale, change, s.data?.seen ?? null) }));
      if (this._state.get().stale && performance.now() - this._cameBackAt < JUST_BACK_MS) this._onDidMissChange.fire();
      return;
    }
    if (event.type === "github") return this._gitHub.applyLiveUpdate(event.github);
    if (event.type === "viewed") return this._viewed?.applyMarks(event.paths, event.viewed);
    if (event.type === "viewed-refused") return this._viewed?.sayRefused(event.reason);
    if (event.type === "drafts") {
      this._agent.handleEvent(event); // first: it tells the new answers from those the page has
      return this._drafts?.addArrived(event.drafts);
    }
    this._agent.handleEvent(event);
  }
}

const FIRST_RETRY_MS = 500;
const MAX_RETRY_MS = 5000;

/** A socket for as long as it lasts: it says when it opened and when it closed, and is closed when stopped. */
export type LiveSocket = { type: "OPENED" | "CLOSED" };

/**
 * The page's live connection, kept up: closed (nit restarting, the laptop waking), it is opened
 * again, waiting twice as long after each try that fails, and from the start once one opened.
 */
export const liveMachine = setup({
  schemas: {
    context: types<{ retryMs: number }>(),
    events: { OPENED: types<object>(), CLOSED: types<object>() },
  },
  actors: { socket: createCallbackLogic<EventObject, undefined, LiveSocket>(noop) },
  delays: { retry: ({ context }) => context.retryMs },
}).createMachine({
  context: { retryMs: FIRST_RETRY_MS },
  initial: "connected",
  states: {
    connected: {
      invoke: { src: "socket" },
      on: { OPENED: { context: { retryMs: FIRST_RETRY_MS } }, CLOSED: { target: "waiting" } },
    },
    waiting: {
      after: {
        retry: ({ context }) => ({
          target: "connected",
          context: { retryMs: Math.min(context.retryMs * 2, MAX_RETRY_MS) },
        }),
      },
    },
  },
});
