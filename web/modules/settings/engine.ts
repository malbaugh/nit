import type { AuthStatus, Prefs } from "~/shared/server/types";

export type Auth = AuthStatus | null;

/** A reviewer's sign-in as an indicator: signed in how, or what's missing. */
export function authStatus(name: string, a: Auth, usingKey: boolean) {
  if (!a) return { tone: "bg-ink-3", text: "Checking…", ok: true };
  if (!a.installed) return { tone: "bg-orange", text: `${name} isn't installed`, ok: false };
  if (usingKey)
    return a.hasKey
      ? { tone: "bg-green", text: "Using your API key", ok: true }
      : { tone: "bg-orange", text: "No API key saved", ok: false };
  return a.loggedIn
    ? {
        tone: "bg-green",
        text: a.method ? (a.method === "claude.ai" ? "Claude subscription" : a.method) : "Signed in",
        ok: true,
      }
    : { tone: "bg-orange", text: "Not signed in", ok: false };
}

/** Whether an API key has something to run on: a key saved for its provider, or a model server. */
export function engineReady(p: Prefs, claude: Auth, codex: Auth) {
  const anthropic = !!claude?.hasKey;
  const openai = !!codex?.hasKey;
  const server = !!p.nitUrl.trim();
  if (p.nitProvider === "anthropic") return anthropic;
  if (p.nitProvider === "openai") return openai;
  if (p.nitProvider === "compatible") return server;
  return anthropic || openai || server;
}

/**
 * What runs AI when nothing is picked: your subscription when Claude Code is signed in, else a
 * saved API key, else Claude Code (which then says to sign in). The server decides the same way.
 */
export function runsWith(p: Prefs, claude: Auth, codex: Auth) {
  if (p.reviewer !== "auto") return p.reviewer;
  const signedIn = !!claude?.installed && !!claude.loggedIn && p.auth !== "apiKey";
  return engineReady(p, claude, codex) && !signedIn ? "nit" : "claude";
}

export type Provider = Exclude<Prefs["nitProvider"], "auto">;

/** Whose API a key runs on: the one picked, else the first that has something saved. */
const providerOf = (p: Prefs, claude: Auth, codex: Auth): Provider =>
  p.nitProvider !== "auto"
    ? p.nitProvider
    : claude?.hasKey
      ? "anthropic"
      : codex?.hasKey
        ? "openai"
        : p.nitUrl.trim()
          ? "compatible"
          : "anthropic";

/**
 * The provider of the API key AI runs on, or null when it runs on a subscription. An agent set to
 * run on a key (a choice from before there was one way to) is an API key to the reader too.
 */
export function keyProvider(p: Prefs, claude: Auth, codex: Auth): Provider | null {
  const runs = runsWith(p, claude, codex);
  if (runs === "nit") return providerOf(p, claude, codex);
  if (runs === "claude" && p.auth === "apiKey") return "anthropic";
  if (runs === "codex" && p.codexAuth === "apiKey") return "openai";
  return null;
}

export const PROVIDERS: { value: Provider; label: string }[] = [
  { value: "anthropic", label: "Anthropic" },
  { value: "openai", label: "OpenAI" },
  { value: "compatible", label: "Another server" },
];

/**
 * Whose API key this is, by the prefix the provider gives its keys: Anthropic's start `sk-ant-`,
 * OpenAI's project and service keys `sk-proj-` and `sk-svcacct-`. Anything else (an old OpenAI
 * key, OpenRouter's `sk-or-`) can't be told apart, and is nobody's here.
 */
export function keyOwner(key: string): "anthropic" | "openai" | null {
  const k = key.trim();
  if (k.startsWith("sk-ant-")) return "anthropic";
  if (k.startsWith("sk-proj-") || k.startsWith("sk-svcacct-")) return "openai";
  return null;
}
