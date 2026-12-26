import { Data, Schema } from "effect";

/**
 * What nit's server answers, checked as it arrives: an answer that doesn't fit is an error where
 * it came in, not a surprise in whatever reads it later. The types come from here.
 */

/** What became of a review, or of one comment, sent to GitHub. */
export const PostResult = Schema.Struct({
  url: Schema.NullOr(Schema.String),
  posted: Schema.Array(Schema.String),
  /** Drafts posted as file comments because their lines aren't in the PR's diff. */
  asFileComments: Schema.Array(Schema.String),
  failed: Schema.Array(Schema.Struct({ id: Schema.String, error: Schema.String })),
  /** GitHub took the comments and refused the verdict: they wait in your pending review there. */
  submitError: Schema.optional(Schema.NullOr(Schema.String)),
});
export type PostResult = typeof PostResult.Type;

/** What went wrong, in the error's own words. */
export const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** nit's server answered a request with an error: its reason, and for a report, what was asked of it. */
export class Refused extends Error {
  readonly _tag = "Refused";
  constructor(
    message: string,
    /** The request, without what was asked about: `GET /api/file`. */
    readonly asked: string,
    readonly status: number,
  ) {
    super(message);
    this.name = "Refused";
  }
}

/**
 * A change was sent and no answer nit can read came back: the connection was lost, or the answer
 * makes no sense. It may have been done all the same, so it isn't simply tried again.
 */
export class Unsure extends Data.TaggedError("Unsure")<{ asked: string; cause: unknown }> {}

/** The requests no server answered, by the error each failed with: what a report says was asked. */
const unanswered = new WeakMap<object, string>();
export const rememberAsked = (error: unknown, asked: string) => {
  if (error instanceof Error) unanswered.set(error, asked);
};
export const askedOf = (error: unknown) =>
  error instanceof Refused ? error.asked : error instanceof Error ? (unanswered.get(error) ?? null) : null;

/**
 * The page couldn't reach nit's server: a request that failed, or a part of the page that didn't
 * load (as Chrome, Firefox and Safari each say it). Anything else broke in the page itself.
 */
export const isUnreachable = (error: unknown) =>
  error instanceof TypeError &&
  /failed to fetch|networkerror|load failed|dynamically imported module|module script failed/i.test(error.message);
