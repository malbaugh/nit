// A debug nit of the test's own, and the repositories it reviews. Nothing here touches your nit,
// your keychain, your GitHub sign-in or your git config: every folder is a new temporary one.

import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createConnection, createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const NIT = resolve(import.meta.dirname, "../crates/target/debug/nit");

/** The settings each test starts from. */
const SETTINGS = [
  "[appearance]",
  "menu-bar = false",
  "[notifications]",
  "enabled = false",
  "[github]",
  "poll-seconds = 0",
  "[ai]",
  "start-language-servers = false",
  "fetch-sources = false",
  "",
].join("\n");

/** Git with no config of yours, so commits read the same on every machine. */
const GIT_ENV = {
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_AUTHOR_NAME: "Ann",
  GIT_AUTHOR_EMAIL: "ann@example.com",
  GIT_COMMITTER_NAME: "Ann",
  GIT_COMMITTER_EMAIL: "ann@example.com",
};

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

export interface Nit {
  /** The home folder it runs in. */
  home: string;
  /** Where the page is: http://nit.localhost:<port>. */
  url: string;
  /** The folder its config.toml is in, so a test can make it read-only. */
  configDir: string;
  /** The first folder on its PATH, so a test can put a program there. */
  binDir: string;
  /**
   * Puts `repo` on the forge nit copies repositories from (`NIT_TEST_FORGE`), as GitHub would
   * have it, so a link to it opens in nit's copy.
   */
  publish(repo: Repo): void;
  /**
   * Opens a review of `repo` against `base` (main) and returns the link that signs a browser in
   * and lands on it: it works once, within two minutes.
   */
  review(repo: Pick<Repo, "dir">, base?: string): string;
  /** Puts back the settings, the theme and the layout a test starts from: every review shares them. */
  reset(): void;
  /** Has its server say more, as `nit --debug` does while it watches, or stop. */
  debug(on: boolean): Promise<void>;
  /** What its server has logged so far, colours taken out. */
  log(): string;
  /** Stops its server and keeps its home: the next review starts it again, remembering what it had. */
  restart(): void;
  stop(): void;
}

/**
 * A nit on a free port, with its own data, settings and keychain, talking to `github`. `binary`
 * must have debug assertions: without them nit ignores NIT_KEYCHAIN_DIR and reads your keychain.
 */
export async function startNit(github: string, { binary = NIT }: { binary?: string } = {}): Promise<Nit> {
  const home = mkdtempSync(join(tmpdir(), "nit-e2e-"));
  const config = join(home, "config");
  const bin = join(home, "bin");
  mkdirSync(join(config, "nit"), { recursive: true });
  mkdirSync(bin);
  // nit reads the GitHub token from gh: this one hands out a token only the fake GitHub takes.
  writeFileSync(join(bin, "gh"), "#!/bin/sh\necho e2e-token\n");
  chmodSync(join(bin, "gh"), 0o755);

  const reset = () => {
    writeFileSync(join(config, "nit/config.toml"), SETTINGS);
    const saved = join(home, "data", "nit.db");
    if (!existsSync(saved)) return;
    const db = new DatabaseSync(saved, { timeout: 5_000 });
    db.exec("delete from setting where key in ('theme', 'layout')");
    db.close();
  };
  reset();

  const port = await freePort();
  const env = {
    HOME: home,
    PATH: `${bin}:/usr/bin:/bin:/usr/sbin:/sbin`,
    TMPDIR: tmpdir(),
    ...GIT_ENV,
    NIT_PORT: String(port),
    NIT_DATA_DIR: join(home, "data"),
    NIT_KEYCHAIN_DIR: join(home, "keychain"),
    XDG_CONFIG_HOME: config,
    GH_CONFIG_DIR: join(home, "gh"),
    NIT_TEST_GITHUB: github,
    NIT_TEST_FORGE: join(home, "forge"),
    NIT_NO_OPEN: "1",
    NIT_NO_UPDATE_CHECK: "1",
  };
  const nit = (cwd: string, args: string[]) =>
    execFileSync(binary, args, { cwd, env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

  return {
    url: `http://nit.localhost:${port}`,
    home,
    configDir: join(config, "nit"),
    binDir: bin,
    reset,
    publish(repo) {
      const bare = join(home, "forge", `${repo.name}.git`);
      mkdirSync(dirname(bare), { recursive: true });
      execFileSync("git", ["clone", "-q", "--bare", repo.dir, bare], { env: { ...process.env, ...GIT_ENV } });
      execFileSync("git", ["config", "uploadpack.allowFilter", "true"], { cwd: bare });
    },
    review(repo, base = "main") {
      const said = nit(repo.dir, [base]);
      const link = said.match(/http:\/\/\S+\/auth\/\S+/)?.[0];
      if (!link) throw new Error(`nit opened no review:\n${said}`);
      return link;
    },
    debug: (on) =>
      new Promise((done, failed) => {
        const socket = createConnection(join(home, "data", "daemon.sock"), () =>
          socket.write(`${JSON.stringify({ cmd: "debug", on })}\n`),
        );
        socket.once("data", () => {
          socket.end();
          done();
        });
        socket.once("error", failed);
      }),
    // biome-ignore lint/suspicious/noControlCharactersInRegex: the escape that starts a colour
    log: () => readFileSync(join(home, "data", "nit.log"), "utf8").replace(/\x1b\[[0-9;]*m/g, ""),
    restart() {
      nit(home, ["stop"]);
    },
    stop() {
      try {
        nit(home, ["stop"]);
      } finally {
        rmSync(home, { recursive: true, force: true });
      }
    },
  };
}

export interface Repo {
  dir: string;
  /** Its name on GitHub: `acme/<a name of its own>`. */
  name: string;
  /** Writes these files (path → text) and commits them on the branch checked out. */
  commit(files: Record<string, string>, message?: string): string;
  /** Writes these files without committing them. */
  write(files: Record<string, string>): void;
  git(...args: string[]): string;
  remove(): void;
}

/**
 * A repository whose origin is a new one under github.com/acme: `main` holds `base`, and `feat`,
 * checked out, holds `feat` on top of it.
 */
export function makeRepo(base: Record<string, string>, feat: Record<string, string>): Repo {
  const dir = mkdtempSync(join(tmpdir(), "nit-e2e-repo-"));
  const git = (...args: string[]) =>
    execFileSync("git", args, { cwd: dir, env: { ...process.env, ...GIT_ENV }, encoding: "utf8" }).trim();
  const write = (files: Record<string, string>) => {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), text);
    }
  };
  const commit = (files: Record<string, string>, message = "Change") => {
    write(files);
    git("add", "-A");
    git("commit", "-q", "-m", message);
    return git("rev-parse", "HEAD");
  };
  git("init", "-q", "-b", "main");
  // A name of its own: nit keeps what you did in a review (viewed marks, drafts) by repository.
  const name = `acme/${dir.split("-").pop()}`;
  git("remote", "add", "origin", `https://github.com/${name}.git`);
  commit(base, "Base");
  // Pushed, as main is: nit fetches nothing it already has.
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  git("checkout", "-q", "-b", "feat");
  commit(feat, "Feature");
  // nit can still be reading it, and git then writes in the folder as it is emptied: tried again.
  const remove = () => rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  return { dir, name, commit, write, git, remove };
}
