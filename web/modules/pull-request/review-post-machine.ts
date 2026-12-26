import { createAsyncLogic, setup, types } from "xstate";
import { reasonOf } from "~/shared/server/answers";
import type { NotPosted, Post, State } from "~/shared/state/state";

/** How sending the review ended. */
export type ReviewOutcome =
  | { type: "posted" }
  /** GitHub took the rest: `failed` are still pending, each with its reason. */
  | { type: "partly"; notPosted: NotPosted; failed: Record<string, NotPosted> }
  /** GitHub took the comments and refused the verdict: they wait in your pending review there. */
  | { type: "held"; notPosted: NotPosted }
  | { type: "failed"; notPosted: NotPosted };

/** How sending one comment ended. */
export type CommentOutcome =
  | { type: "posted" }
  /** GitHub has it in your pending review, and didn't publish it. */
  | { type: "held" }
  | { type: "failed"; notPosted: NotPosted };

/** What stays between posts. */
type Kept = Omit<Post, "sending">;

const without = (refused: Kept["refused"], id: string) => {
  const { [id]: _, ...rest } = refused;
  return rest;
};

/** nit itself broke while posting: what became of it isn't known. */
const broke = (error: unknown): NotPosted => ({
  said: "Something broke.",
  why: `${reasonOf(error)} Check the pull request before you try again.`,
});

/** What stays of a review that was sent. */
const afterReview = ({ refused }: Kept, outcome: ReviewOutcome): Kept => {
  if (outcome.type === "posted") return { held: false, notPosted: null, refused: {} };
  return {
    held: outcome.type === "held",
    notPosted: outcome.notPosted,
    refused: outcome.type === "partly" ? { ...refused, ...outcome.failed } : refused,
  };
};

/** What stays of one comment that was sent. */
const afterComment = ({ held, refused, comment }: Kept & { comment: string }, outcome: CommentOutcome) => ({
  held: held || outcome.type === "held",
  refused: outcome.type === "failed" ? { ...refused, [comment]: outcome.notPosted } : refused,
});

/**
 * Posting to the pull request, one post at a time: only `idle` takes a new one, so a review and
 * a comment, or the same click twice, can't both go. What each sends is `ReviewPostService`'s.
 */
export const reviewPostMachine = setup({
  schemas: {
    context: types<Kept & { comment: string }>(),
    events: { SUBMIT: types<object>(), COMMENT: types<{ id: string }>() },
  },
  actors: {
    sendReview: createAsyncLogic<ReviewOutcome>({
      run: () => Promise.reject(new Error("Nothing sends the review.")),
    }),
    sendComment: createAsyncLogic<CommentOutcome, { id: string }>({
      run: () => Promise.reject(new Error("Nothing sends it.")),
    }),
  },
}).createMachine({
  context: { notPosted: null, held: false, refused: {}, comment: "" },
  initial: "idle",
  states: {
    idle: {
      on: {
        SUBMIT: { target: "sendingReview", context: { notPosted: null } },
        COMMENT: ({ context, event }) => ({
          target: "sendingComment",
          context: { comment: event.id, refused: without(context.refused, event.id) },
        }),
      },
    },
    sendingReview: {
      invoke: {
        src: "sendReview",
        onDone: ({ context, event }) => ({ target: "idle", context: afterReview(context, event.output) }),
        onError: ({ event }) => ({ target: "idle", context: { notPosted: broke(event.error) } }),
      },
    },
    sendingComment: {
      invoke: {
        src: "sendComment",
        input: ({ context }) => ({ id: context.comment }),
        onDone: ({ context, event }) => ({ target: "idle", context: afterComment(context, event.output) }),
        onError: ({ context, event }) => ({
          target: "idle",
          context: afterComment(context, { type: "failed", notPosted: broke(event.error) }),
        }),
      },
    },
  },
});

/** A post is on its way: a comment on its own, or the review. */
export const isPosting = (s: Pick<State, "post">) => s.post.sending !== null;

/** This comment is on its way on its own ("Comment now"). */
export const isCommentPosting = (s: Pick<State, "post">, id: string) =>
  typeof s.post.sending === "object" && s.post.sending?.comment === id;
