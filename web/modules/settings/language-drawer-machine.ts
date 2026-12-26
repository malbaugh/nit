import { createAsyncLogic, setup, types } from "xstate";
import { reasonOf } from "~/shared/server/answers";
import type { ServerSaving } from "~/shared/server/api";

/** What a server written in the form is for: to answer for the language, or to lint its files. */
export type Purpose = "server" | "linter";

/** A save: what it writes, and the repository it is for, as the drawer showed it when sent. */
export type Save = { saving: ServerSaving; review: string | null };

type Context = {
  purpose: Purpose;
  /** The one of yours being changed; null for a new one. */
  was: string | null;
  /** Why the last save didn't happen, said in the form. */
  error: string | null;
};

const writing = (purpose: Purpose, was: string | null) => ({
  target: "writing" as const,
  context: { purpose, was, error: null },
});

/**
 * A language's drawer in Settings: what it shows, the form for a server of yours, and picking one
 * of yours to lint. Only `writing` saves, and a save that fails goes back to the form with why,
 * what was typed kept. What a save sends is the drawer's (`LanguageDrawer.tsx`).
 */
export const languageDrawerMachine = setup({
  schemas: {
    context: types<Context>(),
    events: {
      ADD: types<{ purpose: Purpose }>(),
      EDIT: types<{ id: string; purpose: Purpose }>(),
      PICK_LINTER: types<object>(),
      SAVE: types<Save>(),
      CANCEL: types<object>(),
    },
  },
  states: {
    showing: {},
    picking: {},
    writing: {},
    saving: { schemas: { input: types<Save>() } },
  },
  actors: {
    save: createAsyncLogic<unknown, Save>({ run: () => Promise.reject(new Error("Nothing saves it.")) }),
  },
}).createMachine({
  context: { purpose: "server", was: null, error: null },
  initial: "showing",
  states: {
    showing: {
      on: {
        ADD: ({ event }) => writing(event.purpose, null),
        EDIT: ({ event }) => writing(event.purpose, event.id),
        PICK_LINTER: { target: "picking" },
      },
    },
    picking: {
      on: {
        ADD: ({ event }) => writing(event.purpose, null),
        CANCEL: { target: "showing" },
      },
    },
    writing: {
      on: {
        SAVE: ({ event }) => ({
          target: "saving",
          input: { saving: event.saving, review: event.review },
          context: { error: null },
        }),
        CANCEL: { target: "showing" },
      },
    },
    saving: {
      invoke: {
        src: "save",
        input: ({ input }) => input,
        onDone: { target: "showing" },
        onError: ({ event }) => ({ target: "writing", context: { error: reasonOf(event.error) } }),
      },
    },
  },
});
