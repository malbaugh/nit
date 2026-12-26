import { expect, test } from "bun:test";
import { createActor, createAsyncLogic, waitFor } from "xstate";
import type { ServerSaving } from "~/shared/server/api";
import { languageDrawerMachine, type Save } from "./language-drawer-machine";

const saving: ServerSaving = {
  entry: { id: "tsrs", command: ["tsrs", "--lsp"], extensions: { ts: "typescript" }, initializationOptions: "" },
  was: null,
  language: "typescript",
  role: "server",
};

/** The page, with saves that end as `save` says. */
const begin = (save: (s: Save) => Promise<unknown>) => {
  const saved: Save[] = [];
  const machine = languageDrawerMachine.provide({
    actors: {
      save: createAsyncLogic<unknown, Save>({
        run: ({ input }) => {
          saved.push(input);
          return save(input);
        },
      }),
    },
  });
  return { actor: createActor(machine).start(), saved };
};

test("a server saved from the form goes back to the page, saved for the repository it was sent for", async () => {
  const { actor, saved } = begin(async () => ({ saved: true }));
  actor.send({ type: "ADD", purpose: "server" });
  expect(actor.getSnapshot().matches("writing")).toBe(true);
  expect(actor.getSnapshot().context).toMatchObject({ purpose: "server", was: null });
  actor.send({ type: "SAVE", saving, review: "r1" });
  await waitFor(actor, (s) => s.matches("showing"));
  expect(saved).toEqual([{ saving, review: "r1" }]);
});

test("a save nit refuses goes back to the form, saying why", async () => {
  const { actor } = begin(() => Promise.reject(new Error('It needs a name, like "nixd".')));
  actor.send({ type: "EDIT", id: "tsrs", purpose: "server" });
  actor.send({ type: "SAVE", saving, review: "r1" });
  await waitFor(actor, (s) => s.matches("writing"));
  expect(actor.getSnapshot().context).toMatchObject({ was: "tsrs", error: 'It needs a name, like "nixd".' });
  // Saved again, the error goes while it is tried.
  actor.send({ type: "SAVE", saving, review: "r1" });
  expect(actor.getSnapshot().context.error).toBeNull();
});

test("a linter is picked from yours, or written there", () => {
  const { actor } = begin(async () => ({}));
  actor.send({ type: "PICK_LINTER" });
  expect(actor.getSnapshot().matches("picking")).toBe(true);
  actor.send({ type: "CANCEL" });
  expect(actor.getSnapshot().matches("showing")).toBe(true);
  actor.send({ type: "PICK_LINTER" });
  actor.send({ type: "ADD", purpose: "linter" });
  expect(actor.getSnapshot().context).toMatchObject({ purpose: "linter", was: null });
});

test("one save at a time, and only from the form", () => {
  const { actor, saved } = begin(() => new Promise(() => {}));
  actor.send({ type: "SAVE", saving, review: "r1" });
  expect(saved).toEqual([]);
  actor.send({ type: "ADD", purpose: "server" });
  actor.send({ type: "SAVE", saving, review: "r1" });
  actor.send({ type: "SAVE", saving, review: "r1" });
  actor.send({ type: "CANCEL" });
  expect(saved).toHaveLength(1);
  expect(actor.getSnapshot().matches("saving")).toBe(true);
});
