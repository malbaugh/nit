// What each picture shows: the steps that get there, as a person would take them. It is taken after the last.

import type { Repo } from "../../e2e/nit.ts";
import { CHANGES } from "./repo.ts";
import type { Size, Stage } from "./shots.ts";

type Scene = {
  size?: Size;
  isSplit?: boolean;
  /** A dark theme's id, for a picture that isn't on the site. */
  theme?: string;
  /** Where under docs/public it goes, for a picture that isn't one of the site's. */
  out?: string;
  run(stage: Stage): Promise<Repo>;
};

export const SHOTS: Record<string, Scene> = {
  /** The README's picture: a pull request in the theme nit starts with. */
  hero: {
    size: { width: 1440, height: 900 },
    isSplit: true,
    theme: "zinc-dark",
    out: "media/hero.png",
    async run(s) {
      const repo = await s.open(CHANGES.pull6);
      await s.file("adapters.rs");
      return repo;
    },
  },

  review: {
    size: { width: 1400, height: 780 },
    isSplit: true,
    async run(s) {
      const repo = await s.open();
      await s.file("query.ts");
      return repo;
    },
  },

  suggest: {
    async run(s) {
      const repo = await s.open();
      await s.file("query.ts");
      await s.click(283);
      await s.press("ControlOrMeta+Shift+s");
      // The line is selected: this goes in its place.
      await s.type("  const merge = useQuery({ ...mergeQuery(rev), enabled: takes }).data ?? undefined;");
      await s.press("ControlOrMeta+Enter");
      return repo;
    },
  },

  "pull-request": {
    size: { width: 1160, height: 860 },
    async run(s) {
      const repo = await s.open(CHANGES.pull6);
      await s.press("g p");
      await s.settle(900);
      return repo;
    },
  },

  submit: {
    async run(s) {
      const repo = await s.open();
      await s.file("query.ts");
      await s.click(277);
      await s.press("c");
      await s.type("question: is a draft pull request OPEN here too?");
      await s.press("ControlOrMeta+Enter");
      await s.button(/^Submit review/).click();
      await s.settle(600);
      return repo;
    },
  },

  launchpad: {
    async run(s) {
      const repo = await s.open();
      s.github.waiting = [
        { number: 6, title: "Any language server can be added in config.toml" },
        { number: 2, title: "Fix the tree crash on big reviews, show a loader, and show changed images" },
        { number: 1, title: "fix(perf): improve changed-symbol navigation and outline loading" },
      ].map((pull) => ({ ...pull, repo: "sidwebworks/nit" }));
      await s.page.goto(s.nit.url, { waitUntil: "commit" });
      await s.button(/^Refresh/).click();
      await s.page.getByText(/^Fix the tree crash/).first().waitFor();
      await s.settle(900);
      return repo;
    },
  },
};
