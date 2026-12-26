import { expect, test } from "bun:test";
import type { IGitHubService } from "~/modules/pull-request/github-service";
import type { IUpdateService } from "~/modules/updates/update-service";
import { noop, toDisposable } from "~/shared/lib/lifecycle";
import { Questions } from "~/shared/server/questions";
import type { AgentEvent } from "~/shared/server/types";
import type { IPreferencesService } from "~/shared/services/preferences-service";
import type { IThemeService } from "~/shared/services/theme-service";
import { Store } from "~/shared/state/service";
import { type LiveEnvironment, LiveService, type LiveSlice } from "./live-service";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Enough of a WebSocket for the service: what it sent, and the handlers it set. */
class FakeSocket {
  readyState = 0;
  readonly sent: string[] = [];
  onopen?: (event: Event) => void;
  onmessage?: (event: MessageEvent) => void;
  onclose?: (event: CloseEvent) => void;
  send(data: string) {
    this.sent.push(data);
  }
  close() {
    this.readyState = 3;
  }
}

function setUp(drafts?: ConstructorParameters<typeof LiveService>[10]) {
  const sockets: FakeSocket[] = [];
  const visibility = Object.assign(new EventTarget(), { hidden: false });
  const environment: LiveEnvironment = {
    openSocket: () => {
      const socket = new FakeSocket();
      sockets.push(socket);
      return socket as unknown as WebSocket;
    },
    visibility,
  };
  const heard: string[] = [];
  const questions = new Questions();
  const store = new Store<LiveSlice>({ stale: null, data: null });
  const live = new LiveService(
    store,
    { applySharedTheme: () => heard.push("theme") } as unknown as IThemeService,
    { applySharedPreferences: () => heard.push("prefs") } as unknown as IPreferencesService,
    { handleHello: (build: string) => heard.push(`hello ${build}`) } as unknown as IUpdateService,
    { applyLiveUpdate: () => heard.push("github") } as unknown as IGitHubService,
    { invalidateQueries: async (which) => void heard.push(`${which?.queryKey?.[0]}`) },
    { catchUp: () => heard.push("catch up"), handleEvent: (e: AgentEvent) => heard.push(`agent ${e.type}`) },
    environment,
    undefined,
    undefined,
    drafts,
    questions,
  );
  const receive = (socket: FakeSocket, event: object) =>
    socket.onmessage?.({ data: JSON.stringify(event) } as MessageEvent);
  const openSocket = (socket: FakeSocket) => {
    socket.readyState = 1;
    socket.onopen?.({} as Event);
  };
  return { live, questions, store, sockets, heard, visibility, receive, openSocket };
}

test("each event goes to the service it belongs to, and the agent's to the agent", () => {
  const { live, store, sockets, heard, receive, openSocket } = setUp();
  const connection = live.connect();
  openSocket(sockets[0]);
  for (const type of ["settings", "config", "conflicts", "github", "run"]) receive(sockets[0], { type });
  receive(sockets[0], { type: "hello", build: "b1" });
  receive(sockets[0], { type: "stale", commits: 2, forcePushed: false, baseMoved: false, files: false, seen: 1 });
  expect(heard).toEqual(["catch up", "theme", "prefs", "config", "conflicts", "github", "agent run", "hello b1"]);
  expect(store.get().stale).toEqual({ commits: 2, forcePushed: false, baseMoved: false, files: false, seen: 1 });
  expect(sockets[0].sent).toEqual(['{"visible":true}']);
  connection.dispose();
});

test("a page says what is being written again on each connection, and not on a closed one", async () => {
  let say = (_: string[]) => {};
  const { live, sockets, openSocket } = setUp({
    addArrived: noop,
    tellWriting: (tell) => {
      say = tell;
      tell(["c_1"]);
      return toDisposable(() => {
        say = noop;
      });
    },
  });
  const connection = live.connect();
  openSocket(sockets[0]);
  say([]);
  expect(sockets[0].sent).toEqual(['{"writing":["c_1"]}', '{"visible":true}', '{"writing":[]}']);
  sockets[0].onclose?.({} as CloseEvent);
  say(["c_2"]);
  expect(sockets[0].sent.length).toBe(3);
  await wait(550);
  openSocket(sockets[1]);
  expect(sockets[1].sent[0]).toBe('{"writing":["c_1"]}');
  connection.dispose();
});

test("a dropped connection is opened again, backing off; a closed one is not, and stops hearing visibility", async () => {
  const { live, sockets, visibility, openSocket } = setUp();
  const connection = live.connect();
  sockets[0].onclose?.({} as CloseEvent);
  await wait(550);
  expect(sockets.length).toBe(2);
  openSocket(sockets[1]);
  visibility.dispatchEvent(new Event("visibilitychange"));
  expect(sockets[1].sent.length).toBe(2);
  connection.dispose();
  visibility.dispatchEvent(new Event("visibilitychange"));
  sockets[1].onclose?.({} as CloseEvent);
  await wait(600);
  expect(sockets.length).toBe(2);
  expect(sockets[1].sent.length).toBe(2);
});

test("questions go over the connection, are answered in any order, and fall back once it closes", async () => {
  const { live, questions, sockets, receive, openSocket } = setUp();
  expect(await questions.ask("/api/rating")).toBeNull(); // not up yet: asked as a request
  const connection = live.connect();
  openSocket(sockets[0]);
  const [slow, quick] = [questions.ask("/api/rating"), questions.ask("/api/file?path=a.ts")];
  expect(sockets[0].sent.slice(1).map((said) => JSON.parse(said).get)).toEqual(["/api/rating", "/api/file?path=a.ts"]);
  const [, , { ask }] = sockets[0].sent.map((said) => JSON.parse(said));
  receive(sockets[0], { type: "answer", ask, status: 200, body: { new: "a" } });
  expect(await quick).toEqual({ status: 200, body: { new: "a" } });
  sockets[0].onclose?.({} as CloseEvent);
  expect(await slow).toBeNull();
  connection.dispose();
});

test("a question nobody wants any more is dropped on the server too", async () => {
  const { live, questions, sockets, receive, openSocket } = setUp();
  const connection = live.connect();
  openSocket(sockets[0]);
  const wanted = new AbortController();
  const answer = questions.ask("/api/rating", wanted.signal);
  const { ask } = JSON.parse(sockets[0].sent[1]);
  wanted.abort(new Error("newer version"));
  await expect(answer).rejects.toThrow("newer version");
  expect(JSON.parse(sockets[0].sent[2])).toEqual({ drop: ask });
  receive(sockets[0], { type: "answer", ask, status: 200, body: {} }); // answered as it was dropped
  connection.dispose();
});

test("a change found right after you come back to the tab is one the reload may have missed", () => {
  const { live, sockets, visibility, receive, openSocket } = setUp();
  let missed = 0;
  live.onDidMissChange(() => missed++);
  const connection = live.connect();
  openSocket(sockets[0]);
  const change = { type: "stale", commits: 0, forcePushed: false, baseMoved: false, files: true, seen: 1 };
  receive(sockets[0], change);
  expect(missed).toBe(0); // you were here all along: yours to refresh
  visibility.dispatchEvent(new Event("visibilitychange"));
  receive(sockets[0], { ...change, seen: 2 });
  expect(missed).toBe(1);
  connection.dispose();
});
