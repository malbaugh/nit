// nit's own repository, as a review of one of its real changes finds it.

import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Repo } from "../../e2e/nit.ts";

const ROOT = join(import.meta.dir, "../..");

/** A change to open. What its pull request says is its commit's message, when left out. */
export type Change = { base: string; head: string; branch: string; title?: string; description?: string };

/** What pull request 6 says on GitHub. */
const PULL_6 = `Builds on #5 by @cramt and includes both of their commits as they are: any language server can be added in \`config.toml\`, a mistake in one leaves the others on, and one that isn't found says why.

On top of that:

- Open reviews follow \`config.toml\`: a server you add or fix shows up without \`nit stop\`.
- A server nit knows but you don't have can be installed from Settings → Language servers, which the language's name in the bottom bar opens. The button shows the command: **Run it** runs it, the copy button copies it. The row says while it installs, and why when it didn't.
- nit runs its own command for that server, from your home folder. The page sends only the server's id. Servers you added have no install command, so they get no install button.
- clangd is also found where Homebrew keeps llvm, and Phpactor where Composer puts its programs.

Tried on a Mac with a real install of gopls and with sourcekit-lsp added in \`config.toml\`. Finding clangd in Homebrew's folder hasn't been tried.

Closes #4`;

/** The changes the site and the docs show, each a commit of nit's public history. */
export const CHANGES = {
  /** A merged pull request's files aren't marked as conflicting: three files, two of them read closely. */
  mergeCheck: { base: "8696aa6^", head: "8696aa6", branch: "merged-not-conflicting" },
  /** nit is open source: 728 files at once. */
  openSource: { base: "25e03fc^", head: "25e03fc", branch: "open-source" },
  /** Any language server can be added in config.toml. `NEXT_COMMIT` came after it. */
  servers: { base: "8c0f555^", head: "8c0f555", branch: "language-servers" },
  /** A language server can be installed from nit, which meets `PULL_5` in three files. */
  install: { base: "8c0f555^", head: "0f49119", branch: "install-servers" },
  /** Pull request 6, all of it. */
  pull6: { base: "5103555", head: "d2f8695", branch: "language-servers-pr5", title: "Any language server can be added in config.toml", description: PULL_6 },
} satisfies Record<string, Change>;

export const NEXT_COMMIT = "4107ccb";
export const PULL_5 = "26c7619";

/** A clone of nit with `change` checked out over its base. The commits of pull requests 5 and 6 are fetched from GitHub when missing. */
export function cloneNit({ base, head, branch }: Change): Repo {
  const run = (cwd: string, args: string[]) =>
    execFileSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  try {
    run(ROOT, ["cat-file", "-e", `${NEXT_COMMIT}^{commit}`]);
    run(ROOT, ["cat-file", "-e", `${PULL_5}^{commit}`]);
  } catch {
    run(ROOT, ["fetch", "-q", "https://github.com/sidwebworks/nit.git", "refs/pull/5/head", "refs/pull/6/head"]);
  }
  const home = mkdtempSync(join(tmpdir(), "nit-shots-"));
  const dir = join(home, "nit");
  run(ROOT, ["clone", "-q", "--shared", "--no-checkout", ROOT, dir]);
  const git = (...args: string[]) => run(dir, args);
  git("config", "user.name", "nit");
  git("config", "user.email", "nit@example.com");
  git("remote", "set-url", "origin", "https://github.com/sidwebworks/nit.git");
  git("checkout", "-q", "-B", "main", base);
  // Pushed, as main is: nit fetches nothing it already has.
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  git("checkout", "-q", "-B", branch, head);
  const write = () => {
    throw new Error("What nit's own repository holds is real: check out another commit instead");
  };
  const remove = () => rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  return { dir, name: "sidwebworks/nit", commit: write, write, git, remove };
}

/** Pull request 5 merged into the branch: git stops on what both changed. */
export function mergePull5(repo: Repo) {
  repo.git("branch", "-f", "pr-5", PULL_5);
  try {
    repo.git("merge", "-q", "pr-5");
  } catch {
    // The merge stops on the conflicts, which is the picture.
  }
}
