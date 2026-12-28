// Measures whether nit's tools make an agent a better reviewer: each case's change reviewed by
// the agent with its own tools only (`builtin`), with nit's tools (`nit`), and with them and code
// mode (`code`), scored against the findings the case expects (score.ts).
//
//   mise eval -- [--cases <dir>] [--arms builtin,nit,code] [--agent claude|codex] [--model <m>]
//                [--repeat N] [--baseline <results.json>] [--nit <binary>] [--run]
//
// Without --run it only checks the cases and says what it would run: no model is called. With
// it, each run is an agent session on your own sign-in, and costs what that session costs.
//
// Nothing of yours is changed. Each run reviews a shared clone of the case's repository holding
// only the change (the branch at `head`, `origin/main` at `base`, no other refs, so a later fix
// can't be read), and nit runs as a scratch daemon per arm: its own port, data, settings and
// keychain, no GitHub. The agent keeps your sign-in and runs with your HOME.

import { type ChildProcess, execFileSync, spawn, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { CASES, type Case, reachable, readCases } from "./cases";
import { type Run, type Summary, scored, summarize, table } from "./score";
import { claudeUsage, codexUsage, findingsIn } from "./stream";

/** The arms there are, and what each has. */
export const ARMS = {
  builtin: "the agent's own tools only",
  nit: "and nit's tools, code mode off",
  code: "and nit's tools with code mode",
} as const;
export type Arm = keyof typeof ARMS;

export type Options = {
  cases: string;
  arms: Arm[];
  agent: "claude" | "codex";
  model: string | null;
  repeat: number;
  baseline: string | null;
  nit: string | null;
  run: boolean;
  out: string;
};

/** The options in `argv`, or what is wrong with them. */
export function options(argv: string[], now = new Date()): Options | string {
  const arg = (name: string) => {
    const at = argv.indexOf(`--${name}`);
    return at === -1 ? null : (argv[at + 1] ?? null);
  };
  const arms = (arg("arms") ?? "builtin,nit,code").split(",").filter(Boolean);
  const unknown = arms.filter((a) => !(a in ARMS));
  if (unknown.length) return `no arm ${unknown.join(", ")}: the arms are ${Object.keys(ARMS).join(", ")}`;
  const agent = arg("agent") ?? "claude";
  if (agent !== "claude" && agent !== "codex") return `--agent is claude or codex, not ${agent}`;
  const repeat = Number(arg("repeat") ?? "1");
  if (!Number.isInteger(repeat) || repeat < 1) return "--repeat is a whole number from 1";
  const stamp = now.toISOString().replace(/[:.]/g, "-");
  return {
    cases: resolve(arg("cases") ?? CASES),
    arms: arms as Arm[],
    agent,
    model: arg("model"),
    repeat,
    baseline: arg("baseline") ? resolve(arg("baseline") as string) : null,
    nit: arg("nit") ? resolve(arg("nit") as string) : null,
    run: argv.includes("--run"),
    out: resolve(arg("out") ?? join(homedir(), ".cache", "nit", "evals", stamp)),
  };
}

/** What the agent is asked: the same in every arm. */
export function prompt(c: Case): string {
  return [
    `Review the change on this branch: the commits from ${c.base.slice(0, 12)} (origin/main) to HEAD.`,
    c.about ? `What the change is for: ${c.about}` : "",
    "Read the code it touches and the code that uses it, as you need to. Report real problems only: bugs, breakages for callers, security holes, unhandled cases. Change no file.",
    'End your answer with the findings as a JSON list, and nothing after it: [{"path": "src/file.ts", "line": 12, "title": "one line", "body": "why it is a problem"}]. The line is in the file as the change leaves it. [] when the change has none.',
  ]
    .filter(Boolean)
    .join("\n\n");
}

/** A scratch nit daemon's settings and environment: one per arm that has nit. */
export function daemonEnv(home: string, port: number, codeMode: boolean): Record<string, string> {
  const config = join(home, "config");
  mkdirSync(join(config, "nit"), { recursive: true });
  mkdirSync(join(home, "gh"), { recursive: true });
  writeFileSync(
    join(config, "nit", "config.toml"),
    [
      "[appearance]",
      "menu-bar = false",
      "[notifications]",
      "enabled = false",
      "[github]",
      "poll-seconds = 0",
      "[ai]",
      `code-mode = ${codeMode}`,
      "fetch-sources = false",
      "",
    ].join("\n"),
  );
  return {
    NIT_PORT: String(port),
    NIT_DATA_DIR: join(home, "data"),
    NIT_KEYCHAIN_DIR: join(home, "keychain"),
    XDG_CONFIG_HOME: config,
    GH_CONFIG_DIR: join(home, "gh"),
    NIT_NO_OPEN: "1",
    NIT_NO_UPDATE_CHECK: "1",
  };
}

/** The agent's command for one run: `nit` is the MCP server it gets, none in `builtin`. */
export function agentCommand(
  o: Pick<Options, "agent" | "model">,
  dir: string,
  text: string,
  nit: { binary: string; env: Record<string, string> } | null,
  mcpFile: string,
): { program: string; args: string[] } {
  const server = nit ? { command: nit.binary, args: ["mcp", "--repo", dir], env: nit.env } : null;
  if (o.agent === "claude") {
    writeFileSync(mcpFile, JSON.stringify({ mcpServers: server ? { nit: server } : {} }, null, 2));
    const allowed = ["Read", "Grep", "Glob", "Bash(git diff:*)", "Bash(git log:*)", "Bash(git show:*)"];
    if (nit) allowed.push("mcp__nit");
    return {
      program: "claude",
      args: [
        "-p",
        text,
        "--output-format",
        "stream-json",
        "--verbose",
        "--strict-mcp-config",
        "--mcp-config",
        mcpFile,
        "--allowedTools",
        allowed.join(","),
        "--disallowedTools",
        "Edit,Write,NotebookEdit,WebFetch,WebSearch",
        ...(o.model ? ["--model", o.model] : []),
      ],
    };
  }
  // Codex: the MCP servers replaced whole, so yours aren't in the run.
  const toml = (v: string) => JSON.stringify(v);
  const servers = server
    ? `mcp_servers={nit={command=${toml(server.command)}, args=[${server.args.map(toml).join(", ")}], env={${Object.entries(
        server.env,
      )
        .map(([k, v]) => `${k}=${toml(v)}`)
        .join(", ")}}}}`
    : "mcp_servers={}";
  return {
    program: "codex",
    args: [
      "exec",
      "--json",
      "--ephemeral",
      "--sandbox",
      "read-only",
      "--cd",
      dir,
      "-c",
      servers,
      ...(o.model ? ["--model", o.model] : []),
      text,
    ],
  };
}

const git = (cwd: string, ...args: string[]) =>
  execFileSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();

/** A clone of the case's repository holding only the change, checked out at its head. */
export function checkout(c: Case, dir: string) {
  rmSync(dir, { recursive: true, force: true });
  execFileSync("git", ["clone", "-q", "--shared", "--no-checkout", c.repo, dir], { stdio: "ignore" });
  for (const ref of git(dir, "for-each-ref", "--format=%(refname)").split("\n").filter(Boolean))
    git(dir, "update-ref", "-d", ref);
  git(dir, "checkout", "-q", "-b", "eval", c.head);
  git(dir, "update-ref", "refs/remotes/origin/main", c.base);
  git(dir, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main");
}

function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => done(typeof address === "object" && address ? address.port : 0));
    });
  });
}

/** An optimised nit with debug assertions (it then keeps to NIT_KEYCHAIN_DIR), in its own target folder. */
function build(target: string): string {
  const built = spawnSync(
    "cargo",
    ["build", "--manifest-path", resolve(import.meta.dirname, "../../crates/Cargo.toml"), "--profile", "local", "-p", "nit"],
    { env: { ...process.env, CARGO_TARGET_DIR: target, CARGO_PROFILE_LOCAL_DEBUG_ASSERTIONS: "true" }, stdio: "inherit" },
  );
  if (built.status !== 0) process.exit(built.status ?? 1);
  return join(target, "local", "nit");
}

/** How long one agent run may take. */
const RUN_FOR = 20 * 60 * 1000;

/** Runs `program`, its output and how long it took; killed past [`RUN_FOR`]. */
function ran(program: string, args: string[], cwd: string): Promise<{ out: string; ms: number }> {
  return new Promise((done) => {
    const started = Date.now();
    const child: ChildProcess = spawn(program, args, { cwd, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    child.stdout?.on("data", (d) => {
      out += d;
    });
    child.stderr?.on("data", () => {});
    const timer = setTimeout(() => child.kill("SIGTERM"), RUN_FOR);
    child.on("close", () => {
      clearTimeout(timer);
      done({ out, ms: Date.now() - started });
    });
  });
}

/** Each arm's mean cost in an earlier results file, to say what a run of this one costs. */
export function estimate(before: Summary[], arms: Arm[], runsPerArm: number): string {
  const known = arms.map((a) => before.find((s) => s.arm === a)?.costUsd ?? null);
  if (known.some((c) => c === null))
    return "No earlier run says what each arm costs: run one case once (--repeat 1, one file in --cases) to find out.";
  const total = known.reduce<number>((sum, c) => sum + (c ?? 0), 0) * runsPerArm;
  return `About $${total.toFixed(2)}, at the earlier run's cost per run of each arm.`;
}

async function main() {
  const o = options(process.argv.slice(2));
  if (typeof o === "string") {
    console.error(o);
    process.exit(2);
  }
  const { cases, problems } = readCases(o.cases);
  const unreachable = cases.map(reachable).filter((p): p is string => p !== null);
  for (const p of [...problems, ...unreachable]) console.error(`! ${p}`);
  const ready = cases.filter((c) => reachable(c) === null);
  if (!ready.length) {
    console.error(`No case to run. A case is a JSON file in ${o.cases}: see scripts/eval/README.md.`);
    process.exit(1);
  }
  const before: Summary[] = o.baseline ? JSON.parse(readFileSync(o.baseline, "utf8")).summary : [];
  const runsPerArm = ready.length * o.repeat;
  console.log(`${ready.length} case(s) × ${o.arms.length} arm(s) × ${o.repeat}: ${runsPerArm * o.arms.length} runs of ${o.agent}.`);
  for (const arm of o.arms) console.log(`  ${arm}: ${ARMS[arm]}`);
  for (const c of ready) {
    const stat = git(c.repo, "diff", "--shortstat", c.base, c.head);
    console.log(`  ${c.name}: ${stat || "no change"}, ${c.expected.length} expected finding(s)`);
  }
  console.log(estimate(before, o.arms, runsPerArm));
  if (!o.run) {
    console.log("\nA dry run: nothing was run. Add --run to run them.");
    return;
  }

  mkdirSync(o.out, { recursive: true });
  const binary = o.nit ?? build(join(homedir(), ".cache", "nit", "evals", "target"));
  const daemons = new Map<Arm, Record<string, string>>();
  for (const arm of o.arms.filter((a) => a !== "builtin"))
    daemons.set(arm, daemonEnv(join(o.out, "nit", arm), await freePort(), arm === "code"));
  const runs: Run[] = [];
  try {
    for (const c of ready) {
      for (let i = 1; i <= o.repeat; i++) {
        for (const arm of o.arms) {
          const dir = join(o.out, "work", `${c.name}-${arm}-${i}`);
          checkout(c, dir);
          const env = daemons.get(arm);
          const command = agentCommand(
            o,
            dir,
            prompt(c),
            env ? { binary, env } : null,
            join(o.out, `mcp-${c.name}-${arm}-${i}.json`),
          );
          console.log(`… ${c.name} ${arm} ${i}`);
          const { out, ms } = await ran(command.program, command.args, dir);
          writeFileSync(join(o.out, `${c.name}-${arm}-${i}.jsonl`), out);
          const usage = o.agent === "claude" ? claudeUsage(out) : codexUsage(out);
          const run = scored(c, arm, ms, usage, findingsIn(usage.final));
          runs.push(run);
          console.log(
            `  ${run.found.length}/${c.expected.length} found, ${run.unmatched} unmatched, ${usage.turns} turns${usage.failed ? `, failed: ${usage.failed}` : ""}`,
          );
          rmSync(dir, { recursive: true, force: true });
        }
      }
    }
  } finally {
    for (const env of daemons.values())
      spawnSync(binary, ["stop"], { env: { ...process.env, ...env }, stdio: "ignore" });
  }
  const summary = summarize(runs, ready, o.arms);
  const results = { agent: o.agent, model: o.model, arms: o.arms, cases: ready.map((c) => c.name), runs, summary };
  writeFileSync(join(o.out, "results.json"), JSON.stringify(results, null, 2));
  console.log(`\n${table(summary, before)}\n\nKept in ${join(o.out, "results.json")}: pass it as --baseline next time.`);
}

if (import.meta.main) await main();
