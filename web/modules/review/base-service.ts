import { createActor, waitFor } from "xstate";
import type { IDraftsService } from "~/modules/comments/drafts-service";
import type { IReviewPostService } from "~/modules/pull-request/review-post-service";
import { Emitter, type Event } from "~/shared/lib/event";
import { workMachine } from "~/shared/lib/work";
import type { api } from "~/shared/server/api";
import type { Bases, GitHubState } from "~/shared/server/types";
import type { INotificationService } from "~/shared/services/notification-service";
import { createServiceId, type IStore } from "~/shared/state/service";
import type { State } from "~/shared/state/state";

/** What the review is compared with. */
export interface IBaseService {
  /**
   * Opens the review compared with `base` (a branch or a commit) in place of this one. What you
   * were writing is saved first and goes with it; one that can't be saved keeps you here.
   */
  changeBase(base: string): Promise<void>;
  /**
   * The base being changed to, from the pick until the other review opens (the page leaves);
   * null when none is, or once one couldn't be. A second pick meanwhile is ignored.
   */
  readonly changingTo: string | null;
  readonly onDidChangeChanging: Event<void>;
}

export const IBaseService = createServiceId<IBaseService>("baseService");

/** What the service asks of nit's server. */
export type BaseApi = Pick<typeof api, "changeBase">;

const message = (e: unknown) => (e instanceof Error && e.message ? e.message : "Couldn't change the base.");

export class BaseService implements IBaseService {
  /** The change under way, one at a time. Done, it stands until the page leaves: what was picked stays said meanwhile. */
  private readonly _change = createActor(workMachine, { input: undefined }).start();
  private readonly _didChangeChanging = new Emitter<void>();
  readonly onDidChangeChanging = this._didChangeChanging.event;

  constructor(
    private readonly _state: IStore<Pick<State, "suggesting" | "data">>,
    private readonly _api: BaseApi,
    private readonly _drafts: Pick<IDraftsService, "finishEditing" | "readyToPost">,
    private readonly _reviewPost: Pick<IReviewPostService, "moveSummary">,
    private readonly _notifications: INotificationService,
    /** Goes to the review `id`, leaving this page. */
    private readonly _open: (id: string) => void,
  ) {
    let { changingTo } = this;
    this._change.subscribe(() => {
      if (changingTo === this.changingTo) return;
      changingTo = this.changingTo;
      this._didChangeChanging.fire();
    });
  }

  get changingTo() {
    const now = this._change.getSnapshot();
    return now.matches("working") || now.matches("done") ? now.context.of : null;
  }

  async changeBase(base: string) {
    const s = this._state.get();
    if (this.changingTo !== null || base === s.data?.base) return;
    if (s.suggesting) return this._notifications.info("Finish the suggestion first: ⌘↵ keeps it, Esc drops it.");
    this._change.send({ type: "START", of: base, work: () => this._changeTo(base) });
    await waitFor(this._change, (now) => !now.matches("working"));
  }

  private async _changeTo(base: string) {
    try {
      this._drafts.finishEditing();
      await this._drafts.readyToPost().catch(() => {
        throw new Error("nit couldn't save your comments, so the base stays. Is nit still running?");
      });
      const { id } = await this._api.changeBase(base);
      this._reviewPost.moveSummary(id);
      this._open(id);
    } catch (e) {
      this._notifications.error(message(e));
      throw e;
    }
  }
}

/** The base a folder's uncommitted changes are against: the commit it is on. */
export const UNCOMMITTED = "HEAD";

/** A base as it is named on screen: a full commit by its first characters. */
export const baseName = (base: string) => (/^[0-9a-f]{40}$/.test(base) ? base.slice(0, 7) : base);

/** Where a review goes, in a list: `origin/main`, or that it is what isn't committed. */
export const baseLabel = (base: string) => (base === UNCOMMITTED ? "uncommitted changes" : baseName(base));

/**
 * The pull request's own base, when the review compares with another: where its diff starts isn't
 * where this one does. By commit, not by name: `main` and `origin/main` are often the same one.
 */
export function otherThanPullRequest(s: Pick<State, "github" | "data">): string | null {
  const pr = s.github?.status === "ready" ? s.github.pr : null;
  return pr?.base && pr.mergeBase && s.data && pr.mergeBase !== s.data.mergeBase ? pr.base : null;
}

export type BaseChoice = { base: string; group: "Suggested" | "Compared before" | "Branches"; note?: string };

/**
 * What a review can be compared with, the likeliest first and each once: its pull request's own
 * base, the default branch, what isn't committed, what this folder was compared with before, and
 * every branch, the latest first.
 */
export function baseChoices(bases: Bases, github: GitHubState | null): BaseChoice[] {
  const pr = bases.pullRequest ?? (github?.status === "ready" ? github.pr.base : null);
  const all: BaseChoice[] = [];
  if (pr) all.push({ base: pr, group: "Suggested", note: "the pull request's base" });
  if (bases.default) all.push({ base: bases.default, group: "Suggested", note: "default branch" });
  all.push({ base: UNCOMMITTED, group: "Suggested" });
  for (const base of bases.used) all.push({ base, group: "Compared before" });
  for (const { name, subject } of bases.branches) all.push({ base: name, group: "Branches", note: subject });
  const seen = new Set<string>();
  return all.filter((c) => !seen.has(c.base) && seen.add(c.base));
}

/**
 * The tab's title: which review this is, so several of nit's tabs can be told apart. A pull
 * request is named by its repository on GitHub (its folder is a worktree named after the
 * branch); a branch by the folder it is in.
 */
export function tabTitle(
  data: { repo: string; branch: string; base: string } | null,
  pr: { number: number; title: string; url: string } | null,
): string {
  if (!data) return "nit";
  if (pr) return `#${pr.number} ${pr.title} · ${pr.url.split("/").at(-3)}`;
  return `${data.branch} → ${baseLabel(data.base)} · ${data.repo.split("/").pop()}`;
}
