import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { NotificationService, type ToastManager } from "./notificationService";
import { PreferencesService, type PreferencesSlice } from "./preferencesService";
import { Store } from "./store";
import { DEFAULT_PREFS, type Prefs } from "./types";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function setUp(answer: (patch: Partial<Prefs>) => Promise<unknown>) {
  type Added = { title: string; description?: string; actionProps?: { onClick: () => void } };
  const toasts: Added[] = [];
  const manager = { add: (t: Added) => String(toasts.push(t)), close: () => {} } as unknown as ToastManager;
  const store = new Store<PreferencesSlice>({ prefs: { ...DEFAULT_PREFS, wrap: false } });
  const sent: Partial<Prefs>[] = [];
  const preferences = new PreferencesService(
    store,
    (patch) => {
      sent.push(patch);
      return answer(patch);
    },
    new NotificationService(manager),
    new QueryClient(),
  );
  return { preferences, store, sent, toasts };
}

test("a burst of changes sends one save, after the pause", async () => {
  const { preferences, store, sent } = setUp(async () => ({}));
  preferences.updatePreferences({ wrap: true });
  preferences.updatePreferences({ wrap: false });
  preferences.updatePreferences({ wrap: true });
  expect(store.get().prefs.wrap).toBe(true);
  expect(sent).toEqual([]);
  await wait(350);
  expect(sent).toEqual([{ wrap: true }]);
  preferences.dispose();
});

test("a refused save puts back the value nit last took and says why, and Try again sends it again", async () => {
  const { preferences, store, sent, toasts } = setUp(async () => {
    throw new Error("not a number");
  });
  preferences.updatePreferences({ wrap: true });
  await wait(350);
  expect(store.get().prefs.wrap).toBe(false);
  expect(toasts.map((t) => [t.title, t.description])).toEqual([["Couldn't save that setting", "not a number"]]);
  toasts[0].actionProps?.onClick();
  await wait(350);
  expect(sent).toEqual([{ wrap: true }, { wrap: true }]);
  preferences.dispose();
});

test("an edit made just before the last save is answered is saved too", async () => {
  const { preferences, sent } = setUp(() => wait(300));
  preferences.updatePreferences({ wrap: true }); // sent at 300, answered at 600
  await wait(500);
  preferences.updatePreferences({ wrap: false }); // its pause ends at 800, after that answer
  await wait(800);
  expect(sent).toEqual([{ wrap: true }, { wrap: false }]);
  preferences.dispose();
});

test("preferences from elsewhere wait for a save still on its way, and a change to what is hidden says so", async () => {
  const { preferences, store } = setUp(() => wait(100));
  let reloads = 0;
  preferences.onDidChangeHiddenChanges(() => reloads++);
  preferences.updatePreferences({ wrap: true });
  preferences.applySharedPreferences({ ...DEFAULT_PREFS, wrap: false, pollSeconds: 60 });
  expect(store.get().prefs.wrap).toBe(true);
  expect(store.get().prefs.pollSeconds).toBe(60); // no save of it pending here: the other tab's stands
  await wait(500);
  preferences.applySharedPreferences({ ...DEFAULT_PREFS, wrap: true, hideWhitespace: true });
  expect(store.get().prefs.hideWhitespace).toBe(true);
  expect(reloads).toBe(1);
  preferences.dispose();
});
