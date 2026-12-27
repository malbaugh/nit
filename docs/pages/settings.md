# Settings and .nit.toml

Make nit look and work the way you like, for every review or for one repository.

`key:settings` opens Settings from a review, and so does Settings at the foot of the Launchpad's sidebar. A change applies at once and is kept for every review. Type in its search to find a setting on any page.

## Where they're kept

Your settings are in `~/.config/nit/config.toml`. You can edit it by hand: nit reads it again when Settings opens. A repository's `.nit.toml` overrides them for that repository.

## What's in it

- Appearance: a theme for light and one for dark, the code's size, colours for your vision, less motion, the two panes, and whether reviews open in focus mode.
- Diff: split or unified, how a change is marked, the minimap and sticky scroll, what is left out and what is set aside.
- Notifications: when nit tells you something, like someone asking for your review.
- AI and MCP: which AI nit uses, and what your agent's tools may do.
- Language servers: each language nit reads, the server that answers for it and its linters. A language's Settings opens it in a drawer, which chooses its server, adds your own, and adds linters.
- Plugins: your plugins, from the `plugins` folder beside config.toml, each with a switch. Off (`on = false` under `[plugins.<name>]`), its commands aren't offered and its scanners don't run. A plugin opens in a drawer with its commands, where each is offered and its key, its log, and its folder and `plugin.lua` a click away. One nit turned off for failing too often is turned back on there. One whose `plugin.lua` can't be read shows its error, opens at that line, and Check again reads it once you've fixed it. The last tile, **Add a plugin**, opens the plugins folder.
- Security: the scanners that check each review, and the least severe finding shown. See Security scanners, below.
- Connections: your GitHub account, how often nit checks it, viewed marks in step with the pull request, and the Open in nit bookmark.
- Commands: your editor, which `key:open-in-editor` opens, and how pull requests are checked out.
- About: your version, updates and every release's notes.

## Security scanners

nit scans each review with the scanners you have installed: Trivy, Semgrep, OSV-Scanner, Gitleaks, Grype and Snyk. They run in the review's own checkout, so your repository's own config for each applies, like Trivy's `trivy.yaml` and `.trivyignore`. What they find in the changed files shows in the bottom bar and under the lines, each with the scanner's name.

- Settings → Security lists each scanner. Turn one off with its switch. One you don't have shows the command that installs it.
- Before Trivy downloads its vulnerability database the first time, about 2 GB, nit asks.
- On a review with a pull request, GitHub's Dependabot and code scanning alerts show too. See [The pull request](#pull-request).
- In the file it's `[security]`: `severity` (`low`, `medium`, `high` or `critical`), `github`, and `on` under each scanner's own table, like `[security.semgrep]`. Trivy's table also takes `scanners`: `vuln`, `secret` and `misconfig`.
- A scanner nit doesn't know comes from a plugin of yours: one that prints SARIF. A repository's files can't add one.

```toml
[security]
severity = "medium"

[security.snyk]
on = false
```

## Themes from your editor

Themes you have installed in VS Code, Cursor or Windsurf are in the theme lists too, beside nit's own.

## Easier to see

Both are in Settings → Appearance, and work with any theme:

- Colour vision: pick Red–green or Blue–yellow for added lines, removed lines and warnings in colours you can tell apart. In the file it's `color-vision` under `[appearance]`: `standard`, `red-green` or `blue-yellow`.
- Reduce motion: nothing slides, fades or spins. It's always on when your system asks for less motion. In the file it's `reduce-motion` under `[appearance]`.

## Shortcuts

Keyboard shortcuts, at the foot of the list, are on their own page: see [Keyboard](#keyboard).
