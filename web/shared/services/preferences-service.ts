import { Debouncer } from "@tanstack/pacer/debouncer";
import type { QueryClient } from "@tanstack/react-query";
import { disposablePacer } from "../lib/async";
import { Emitter, type Event } from "../lib/event";
import { Disposable } from "../lib/lifecycle";
import { reasonOf } from "../server/answers";
import { aiRunsQuery, configQuery } from "../server/query";
import { DEFAULT_PREFS, type Prefs } from "../server/wire";
import type { IStore } from "../state/service";
import { createServiceId } from "../state/service";
import type { State } from "../state/state";
import type { INotificationService } from "./notification-service";

/** The store's fields this service owns. */
export type PreferencesSlice = Pick<State, "prefs">;

/** Your preferences as the page starts: the saved ones the server put in the boot script. */
export const initialPreferences = (): Prefs => ({
  ...DEFAULT_PREFS,
  ...globalThis.nitPrefs,
});

/** What the diff leaves out, as the server names it (Settings → Diff → Hide). */
export const hiddenChangeKindsOf = (prefs: Prefs) =>
  [
    prefs.hideWhitespace && "space",
    prefs.hideLayout && "layout",
    prefs.hideTrailingCommas && "commas",
    prefs.hideImportOrder && "imports",
  ].filter((kind): kind is string => !!kind);

/**
 * Your preferences (the settings screen), saved for every review. A change shows on the page at
 * once and is saved, each preference on its own (a number after a pause); a save nit refuses puts that one
 * back and says why in a toast, with Try again.
 */
export interface IPreferencesService {
  /** What the diff leaves out changed: the review must be read again. */
  readonly onDidChangeHiddenChanges: Event<void>;
  updatePreferences(patch: Partial<Prefs>): void;
  /**
   * Preferences saved in another tab or another repo's nit, as they stand now. An edit made here
   * that's still being saved wins: it's the newer one, and its own echo arrives right after.
   */
  applySharedPreferences(prefs: Prefs): void;
}

export const IPreferencesService = createServiceId<IPreferencesService>("preferencesService");

/** A stepper held down sends one save, not twenty. */
const SAVE_PAUSE_MS = 300;

export class PreferencesService extends Disposable implements IPreferencesService {
  private readonly _onDidChangeHiddenChanges = this._register(new Emitter<void>());
  readonly onDidChangeHiddenChanges = this._onDidChangeHiddenChanges.event;

  /** The last value nit took, per preference: what a refusal puts back. */
  private readonly _savedValueByKey: Partial<Prefs> = {};
  /**
   * The pause before each preference is saved. Pacer's plain Debouncer, with the save outside it:
   * an AsyncDebouncer clears the waiting call when an older save is answered, so an edit made
   * just before that answer was lost.
   */
  private readonly _saveDebouncersByKey: Partial<Record<keyof Prefs, Debouncer<() => void>>> = {};
  /** Saves sent or waiting, per preference: while any are, a shared echo doesn't overwrite the page. */
  private readonly _pendingSavesByKey = new Map<keyof Prefs, number>();

  constructor(
    private readonly _state: IStore<PreferencesSlice>,
    private readonly _savePreferences: (patch: Partial<Prefs>) => Promise<unknown>,
    private readonly _notifications: INotificationService,
    private readonly _queryClient: Pick<QueryClient, "invalidateQueries">,
  ) {
    super();
  }

  updatePreferences(patch: Partial<Prefs>) {
    const prefs = this._state.get().prefs;
    for (const key of Object.keys(patch) as (keyof Prefs)[]) {
      if (!(key in this._savedValueByKey)) Object.assign(this._savedValueByKey, { [key]: prefs[key] });
      const debouncer = this._saveDebouncerFor(key);
      if (!debouncer.store.state.isPending) this._countPendingSave(key, 1); // one per save, not per call
      debouncer.maybeExecute();
    }
    this._showPreferences(patch);
    // What is picked is saved at once, so a reload right after keeps it; only a number is held down
    // on its stepper. Picked again while that save is on its way, it waits too: two saves side by
    // side could land in either order.
    for (const key of Object.keys(patch) as (keyof Prefs)[])
      if (typeof patch[key] !== "number" && this._pendingSavesByKey.get(key) === 1) this._saveDebouncerFor(key).flush();
  }

  private _saveDebouncerFor(key: keyof Prefs) {
    this._saveDebouncersByKey[key] ??= this._register(
      disposablePacer(new Debouncer<() => void>(() => void this._save(key), { wait: SAVE_PAUSE_MS })),
    );
    return this._saveDebouncersByKey[key];
  }

  applySharedPreferences(shared: Prefs) {
    const current = this._state.get().prefs;
    const prefs = { ...shared };
    for (const key of Object.keys(prefs) as (keyof Prefs)[])
      if (this._pendingSavesByKey.has(key)) Object.assign(prefs, { [key]: current[key] });
      else if (key in this._savedValueByKey) Object.assign(this._savedValueByKey, { [key]: shared[key] });
    if (JSON.stringify(prefs) === JSON.stringify(current)) return;
    const isHiddenChanged = hiddenChangeKindsOf(prefs).join() !== hiddenChangeKindsOf(current).join();
    this._state.set({ prefs });
    void this._queryClient.invalidateQueries({ queryKey: configQuery.queryKey });
    void this._queryClient.invalidateQueries({ queryKey: aiRunsQuery.queryKey });
    if (isHiddenChanged) this._onDidChangeHiddenChanges.fire();
  }

  /** Sends the preference as it stands now; a refusal puts back only what was refused. */
  private async _save(key: keyof Prefs) {
    const sent = this._state.get().prefs[key];
    try {
      await this._savePreferences({ [key]: sent });
      Object.assign(this._savedValueByKey, { [key]: sent });
      void this._queryClient.invalidateQueries({ queryKey: configQuery.queryKey }); // Settings reads the file again
      void this._queryClient.invalidateQueries({ queryKey: aiRunsQuery.queryKey }); // the server decides what runs AI
    } catch (error) {
      const reason = reasonOf(error, "nit didn't take this value.");
      // A newer edit of the same preference is on its own way: leave it.
      if (this._state.get().prefs[key] === sent) this._showPreferences({ [key]: this._savedValueByKey[key] });
      this._notifications.error("Couldn't save that setting", {
        why: reason,
        again: () => this.updatePreferences({ [key]: sent }),
      });
    } finally {
      this._countPendingSave(key, -1);
    }
  }

  /** The value on the page, and the review read again when it changes what the diff leaves out. */
  private _showPreferences(patch: Partial<Prefs>) {
    const before = hiddenChangeKindsOf(this._state.get().prefs).join();
    this._state.set((s) => ({ prefs: { ...s.prefs, ...patch } }));
    if (hiddenChangeKindsOf(this._state.get().prefs).join() !== before) this._onDidChangeHiddenChanges.fire();
  }

  private _countPendingSave(key: keyof Prefs, by: number) {
    const count = (this._pendingSavesByKey.get(key) ?? 0) + by;
    if (count > 0) this._pendingSavesByKey.set(key, count);
    else this._pendingSavesByKey.delete(key);
  }
}
