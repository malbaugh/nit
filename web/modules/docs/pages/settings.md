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
- Languages: the languages nit reads, and the language servers it can ask.
- Connections: your GitHub account, how often nit checks it, viewed marks in step with the pull request, and the Open in nit bookmark.
- Commands: your editor, which `key:open-in-editor` opens, and how pull requests are checked out.
- About: your version, updates and every release's notes.

## Themes from your editor

Themes you have installed in VS Code, Cursor or Windsurf are in the theme lists too, beside nit's own.

## Easier to see

Both are in Settings → Appearance, and work with any theme:

- Colour vision: pick Red–green or Blue–yellow for added lines, removed lines and warnings in colours you can tell apart. In the file it's `color-vision` under `[appearance]`: `standard`, `red-green` or `blue-yellow`.
- Reduce motion: nothing slides, fades or spins. It's always on when your system asks for less motion. In the file it's `reduce-motion` under `[appearance]`.

## Shortcuts

Keyboard shortcuts, at the foot of the list, are on their own page: see [Keyboard](#keyboard).
