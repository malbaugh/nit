import { afterEach, expect, test } from "bun:test";
import { Effect, Result } from "effect";
import { api, linesOf } from "./api";

const streamOf = (chunks: string[]) =>
  new ReadableStream<Uint8Array<ArrayBuffer>>({
    start(controller) {
      for (const c of chunks) controller.enqueue(new TextEncoder().encode(c));
      controller.close();
    },
  });

test("a stream's lines come whole, however its pieces fall", async () => {
  const lines: string[] = [];
  for await (const line of linesOf(streamOf(['{"start":"a"}\n{"do', 'ne":"a"}\n{"review":', "{", '"patch":"x"}}\n'])))
    lines.push(line);
  expect(lines).toEqual(['{"start":"a"}', '{"done":"a"}', '{"review":{"patch":"x"}}']);
});

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});
/** How posting a review ends when nit's server gives this answer. */
const postingWith = (answer: () => Promise<Response>) => {
  globalThis.fetch = answer as unknown as typeof fetch;
  return Effect.runPromise(Effect.result(api.postReview("COMMENT", "", ["a"])));
};
const posted = { url: null, posted: ["a"], asFileComments: [], failed: [], unchecked: [] };

test("a posted review's answer is read, and a refusal comes with the server's reason", async () => {
  expect(await postingWith(async () => Response.json(posted))).toEqual(Result.succeed(posted));
  const refused = await postingWith(async () => Response.json({ error: "Not your pull request" }, { status: 502 }));
  expect(refused).toMatchObject({ failure: { _tag: "Refused", message: "Not your pull request", status: 502 } });
});

test("a posted review whose answer is lost or makes no sense may have posted: it is never a refusal", async () => {
  const answers = [
    () => Promise.reject(new TypeError("Failed to fetch")),
    async () => new Response('{"posted": ["a"'),
    async () => Response.json({ posted: "a" }),
  ];
  for (const answer of answers) expect(await postingWith(answer)).toMatchObject({ failure: { _tag: "Unsure" } });
});

test("AI that didn't start says which way: locked, signed out of GitHub, refused, or no answer to say", async () => {
  const learning = (status: number, body: unknown) => {
    globalThis.fetch = (async () => Response.json(body, { status })) as unknown as typeof fetch;
    return Effect.runPromise(Effect.result(api.learn()));
  };
  const locked = { error: "AI features are part of nit Pro.", locked: { locked: "no-key" } };
  expect(await learning(402, locked)).toMatchObject({ failure: { _tag: "Locked", reason: "no-key" } });
  const signedOut = { error: "Not signed in to GitHub. Sign in to read past reviews.", signedOut: true };
  expect(await learning(409, signedOut)).toMatchObject({ failure: { _tag: "NeedsGitHub" } });
  expect(await learning(409, { error: "AI is busy" })).toMatchObject({ failure: { _tag: "Refused" } });
  expect(await learning(200, { job: null })).toMatchObject({ failure: { _tag: "Unsure" } });
  const job = { id: "j1", kind: "learn", state: "running" };
  expect(await learning(200, { job })).toMatchObject({ success: { job } });
});

test("the theme is read from the boot script, never from the error in its place", async () => {
  globalThis.fetch = (async () => new Response("theme()")) as unknown as typeof fetch;
  expect(await api.bootScript()).toBe("theme()");
  globalThis.fetch = (async () => new Response("nit is starting", { status: 503 })) as unknown as typeof fetch;
  await expect(api.bootScript()).rejects.toThrow("HTTP 503");
});
