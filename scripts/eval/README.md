# Review evals

Whether nit's tools make an agent a better reviewer, measured on changes you choose. Each case is reviewed by the agent in three arms:

- `builtin`: the agent's own tools only.
- `nit`: with nit's tools, code mode off.
- `code`: with nit's tools and code mode (`execute`).

Each run is scored against the findings the case expects. A finding counts when it is in the same file, within 3 lines, and says one of the expected words. Findings that match nothing are counted as unmatched, not as wrong. The report also has turns, tool calls, `execute` calls, tokens, cost and time per run.

```sh
mise eval                                   # a dry run: checks the cases, says what it would run
mise eval -- --run                          # runs them, on your Claude Code sign-in
mise eval -- --run --baseline <results.json> --arms nit,code --repeat 3
mise eval -- --agent codex --model gpt-5.5  # Codex instead; it doesn't say what a run costs
```

Without `--run` no model is called. With it, every run is a real agent session and costs what it costs. The dry run estimates the cost from a `--baseline` results file; with none, run one case once first.

## Cases stay on your machine

Cases are read from `~/.config/nit/evals/cases` (or `--cases <dir>`), and results go to `~/.cache/nit/evals/<time>`. Neither is in this repository: a private repository's code and its reviews never go into nit's.

A case is one JSON file:

```json
{
  "repo": "~/code/shop",
  "base": "1a2b3c4",
  "head": "5d6e7f8",
  "about": "Prices are stored in cents.",
  "expected": [
    { "id": "units", "path": "src/pay.ts", "lines": [12, 14], "words": ["cents", "dollars"] }
  ]
}
```

`lines` are in the file as the change leaves it. `expected` is `[]` for a change known to be clean, which measures noise. A good source of cases is a merged pull request whose bug was found later: `head` is the pull request, and the fix says what to expect.

## What each run gets

A clone of the repository holding only the change: the branch at `head` and `origin/main` at `base`, with no other refs, so a later fix can't be read. Your repository isn't touched. nit runs as a scratch daemon per arm, built from this checkout with debug assertions, with its own port, data, settings and keychain, and no GitHub. A binary given with `--nit` keeps to its own keychain only if it was built with debug assertions too: a release build uses your OS keychain. The agent keeps your sign-in and gets only the MCP servers of its arm: Claude Code with `--strict-mcp-config`, read-only tools and no edits; Codex in a read-only sandbox.
