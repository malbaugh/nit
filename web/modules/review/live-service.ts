import { createActor, createCallbackLogic, type EventObject, setup, types } from "xstate";
import type { IDraftsService } from "~/modules/comments/drafts-service";
import { Emitter, type Event, onDom } from "~/shared/lib/event";
import { Disposable, DisposableStore, type IDisposable, noop, toDisposable } from "~/shared/lib/lifecycle";
import type { Answer, Questions } from "~/shared/server/questions";
import type { LiveEvent } from "~/shared/server/wire";
import { createServiceId, type IStore } from "~/shared/state/service";
import type { State } from "~/shared/state/state";
import { afterChange } from "./live";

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

/**
 * What is done with each event the stream sends, by its type, so a new type of event has to be
 * given one. What changed underneath the review (`stale`) is this service's own.
 */
export type LiveHandlers = {
  [T in Exclude<LiveEvent["type"], "stale">]: (event: Extract<LiveEvent, { type: T }>) => void;
};

/** What else the connection serves while it is up. */
export type LiveParts = {
  /** The connection is (back) up: pick up what was said while away. */
  onOpen(): void;
  /** The connection closed: nit may be gone. */
  onLost?(): void;
  questions?: Pick<Questions, "connect" | "receive">;
  drafts?: Pick<IDraftsService, "tellWriting">;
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
    private readonly _handlers: LiveHandlers,
    private readonly _environment: LiveEnvironment,
    private readonly _parts: LiveParts,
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
      const { questions, drafts, onOpen } = this._parts;
      if (questions) whileOpen.add(questions.connect(send));
      if (drafts) whileOpen.add(drafts.tellWriting((ids) => send({ writing: ids })));
      whileOpen.add(onDom(visibility, "visibilitychange", sayVisible));
      sayVisible();
      onOpen();
    };
    socket.onmessage = (message) => {
      const said = JSON.parse(message.data as string) as LiveEvent | Answer;
      if (said.type === "answer") this._parts.questions?.receive(said);
      else this._handleEvent(said);
    };
    socket.onclose = () => {
      this._parts.onLost?.();
      say({ type: "CLOSED" });
    };
    return () => {
      socket.onclose = null;
      whileOpen.dispose();
      socket.close();
    };
  }

  private _handleEvent(event: LiveEvent) {
    if (event.type !== "stale") return (this._handlers[event.type] as (event: LiveEvent) => void)(event);
    // What changed underneath the review: a marker for the code, the conversation in place.
    const { type: _, ...change } = event;
    this._state.set((s) => ({ stale: afterChange(s.stale, change, s.data?.seen ?? null) }));
    if (this._state.get().stale && performance.now() - this._cameBackAt < JUST_BACK_MS) this._onDidMissChange.fire();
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
