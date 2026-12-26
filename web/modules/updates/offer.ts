import type { LiveEvent } from "~/shared/server/wire";

// How nit updates itself, said once: the menu bar's panel reads this too, and must not load the update service.

/** A newer nit, and how this one is installed. */
export type AvailableUpdate = {
  current: string;
  latest: string;
  install: Extract<LiveEvent, { type: "update" }>["install"];
  auto: boolean;
};

/**
 * Whether nit installs this update itself, once no AI job is running: the setting is on and this
 * nit is a release of its own. Homebrew's copy and a build from source are never updated for you.
 */
export const installsItself = (update: Pick<AvailableUpdate, "auto" | "install">) =>
  update.auto && update.install === "binary";

/** How a nit built from source is updated. */
export const FROM_SOURCE = "git pull, then mise build.";
