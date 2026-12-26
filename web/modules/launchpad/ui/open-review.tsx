import { useActor } from "@xstate/react";
import { useEffect } from "react";
import { createCallbackLogic, type EventObject, setup, types } from "xstate";
import { ErrorScreen } from "~/modules/report/ui/ErrorScreen";
import { onDom } from "~/shared/lib/event";
import { type LoadEvent, type LoadStep, stepped } from "~/shared/lib/work";
import { api } from "~/shared/server/api";
import { goToReview } from "~/shared/state/last-seen";
import { AllReviews } from "~/ui/EmptyState";
import { Loader } from "~/ui/Loader";

export type OpenReview = {
  /**
   * Asks nit for the review, saying each step as the server does: its id, and where in it to go
   * (`?open=src/x.ts&line=12`), when somewhere.
   */
  ask: (onStep: (event: LoadEvent) => void) => Promise<{ id: string; at?: string }>;
  /** It opened after you had left it. */
  onOpenedLate?: () => void;
  onFail?: (error: unknown) => void;
};

type Said =
  | { type: "STEP"; step: LoadEvent }
  | { type: "OPENED"; id: string; at?: string }
  | { type: "FAILED"; error: unknown };

/** Asks for the review and reports it. One that was left has nobody to take anywhere. */
const ask = createCallbackLogic<EventObject, OpenReview, Said>(({ sendBack, input }) => {
  let isLeft = false;
  input
    .ask((step) => sendBack({ type: "STEP", step }))
    .then(
      ({ id, at }) => (isLeft ? input.onOpenedLate?.() : sendBack({ type: "OPENED", id, at })),
      (error: unknown) => sendBack({ type: "FAILED", error }),
    );
  return () => {
    isLeft = true;
  };
});

/**
 * Opening a review from a page that isn't one: its steps as the server says them, then its own
 * page, which goes on from them. Leaving goes back to the page: the review still opens on the server.
 */
export const openReviewMachine = setup({
  schemas: {
    input: types<{
      /** Goes to the review's page: `assign`, or `replace` for a page that only led there. */
      go: (path: string) => void;
      /** Steps this page has had already, shown before the server's; they aren't the review's. */
      had?: LoadStep[];
    }>(),
    context: types<{
      go: (path: string) => void;
      had: LoadStep[];
      steps: LoadStep[];
      since: number;
      error: unknown;
    }>(),
    events: {
      /** `at` is on `performance.now()`'s clock. */
      OPEN: types<OpenReview & { at: number }>(),
      LEAVE: types<object>(),
      STEP: types<{ step: LoadEvent }>(),
      OPENED: types<{ id: string; at?: string }>(),
      FAILED: types<{ error: unknown }>(),
    },
  },
  states: {
    closed: {},
    opening: { schemas: { input: types<OpenReview & { at: number }>() } },
    leaving: {},
    failed: {},
  },
  actors: { ask },
}).createMachine({
  context: ({ input }) => ({ go: input.go, had: input.had ?? [], steps: [], since: 0, error: null }),
  initial: "closed",
  states: {
    closed: { on: { OPEN: ({ event }) => ({ target: "opening", input: event }) } },
    opening: {
      entry: ({ context, input }) => ({
        context: { steps: context.had, since: context.had.length ? 0 : input.at },
      }),
      invoke: { src: "ask", input: ({ input }) => input },
      on: {
        STEP: ({ context, event }) => ({ context: { steps: stepped(context.steps, event.step) } }),
        OPENED: ({ context, event }, enq) => {
          enq(goToReview, event.id, context.steps.slice(context.had.length), context.go, event.at);
          return { target: "leaving" };
        },
        FAILED: ({ event, input }, enq) => {
          enq(() => input.onFail?.(event.error));
          return { target: "failed", context: { error: event.error } };
        },
        LEAVE: { target: "closed" },
      },
    },
    /** Its page is loading. Back from it, the browser may show this one as it was left. */
    leaving: { on: { LEAVE: { target: "closed" } } },
    failed: { on: { OPEN: ({ event }) => ({ target: "opening", input: event }) } },
  },
});

/** Opening a review from this page (`openReviewMachine`): what the loader shows of it, and the way back. */
export function useOpening() {
  const [now, send] = useActor(openReviewMachine, { input: { go: (path) => location.assign(path) } });
  useEffect(() => {
    const shown = onDom(window, "pageshow", (e) => {
      if (e.persisted) send({ type: "LEAVE" });
    });
    return () => shown.dispose();
  }, [send]);
  const isOpening = now.matches("opening") || now.matches("leaving");
  return {
    opening: isOpening ? { since: now.context.since, steps: now.context.steps } : null,
    open: (review: OpenReview) => send({ type: "OPEN", at: performance.now(), ...review }),
    leave: () => send({ type: "LEAVE" }),
  };
}

/** This page's own first step, as index.html showed it: it is over by the time there is code to say so. */
const pageLoaded = (): LoadStep[] => [
  { label: "Loading nit", startedAt: 0, done: true, ms: Math.round(performance.now()) },
];

/** What a link names, for a title: `acme/shop #7` for a pull request, else `acme/shop`. */
export function linkTitle(pathname: string) {
  const [, , owner = "", repo = "", ...page] = pathname.split("/");
  // GitLab puts its pages under `-/`.
  const [kind, number] = page[0] === "-" ? page.slice(1) : page;
  const repository = `${owner}/${repo.replace(/\.git$/, "")}`;
  return /^(pull|pulls|merge_requests)$/.test(kind ?? "") && /^\d+$/.test(number ?? "")
    ? `${repository} #${number}`
    : repository;
}

/**
 * A link to a page of a repository (`nit://github.com/acme/shop/blob/main/x.ts#L12`, or a pull
 * request's): its review opens in this tab, at the file and line it names. Which folder it opens
 * in is the server's to say (`daemon/links.rs`).
 */
export function OpenLink() {
  const [now, send] = useActor(openReviewMachine, {
    input: { go: (path) => location.replace(path), had: pageLoaded() },
  });
  const link = `${location.pathname}${location.hash}`;
  useEffect(() => {
    send({ type: "OPEN", at: performance.now(), ask: (onStep) => api.openLink(link, onStep) });
  }, [send, link]);
  return now.matches("failed") ? (
    <ErrorScreen
      error={now.context.error}
      title={`${linkTitle(location.pathname)} didn't open`}
      actions={<AllReviews tone="primary" />}
    />
  ) : (
    <Loader steps={now.context.steps} since={0} />
  );
}
