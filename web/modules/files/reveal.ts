import { currentFileOf } from "~/modules/review/review-service";
import { isFileSetAside } from "~/modules/review/viewed-service";
import { retryEachFrame } from "~/shared/lib/async";
import { basename } from "~/shared/lib/words";
import { ILayoutService, isFilesPanelShown } from "~/shared/services/layout-service";
import { INotificationService } from "~/shared/services/notification-service";
import { IPreferencesService } from "~/shared/services/preferences-service";
import type { ServiceAccessor } from "~/shared/state/service";
import { getState, setState } from "~/shared/state/state";

/** Frames to wait for the reading order to draw a row, once the file list has opened. */
const ROW_FRAMES = 20;

/**
 * Shows the open file in the file list, as an editor's "select opened file" does: the list is
 * opened if it was closed, its filter cleared, the file's folders opened and its row brought to
 * the middle. A file the list doesn't hold is said so.
 */
export function revealOpenFile(services: ServiceAccessor) {
  const s = getState();
  const path = s.browse?.path ?? currentFileOf(s)?.name;
  if (!path) return;
  const name = basename(path);
  const notifications = services.get(INotificationService);
  if (!s.files.some((f) => f.name === path))
    return notifications.notify(`${name} isn't one of the changed files, so the file list doesn't have it.`);
  if (isFileSetAside(path, s))
    return notifications.notify(`${name} is set aside. The eye in the file list shows it again.`);
  const guided = s.prefs.guided && !!s.data?.guide;
  if (guided && !s.data?.guide?.some((c) => c.files.includes(path)))
    return notifications.notify(`${name} isn't in the reading order.`, {
      label: "Show the tree",
      run: () => services.get(IPreferencesService).updatePreferences({ guided: false }),
    });
  const wasOpen = isFilesPanelShown(s) && !s.searchOpen && s.fileScope !== "all";
  setState({ searchOpen: false, fileScope: "changed" });
  services.get(ILayoutService).showPanel("files", true);
  if (!guided) {
    // A tree that just opened draws with every folder open and its file in view already.
    if (!wasOpen || tree.reveal?.(path)) return;
    return notifications.notify(`Couldn't find ${name} in the file list.`);
  }
  // The reading order has no folders to open: its row only needs to be in view, once it is drawn.
  retryEachFrame(() => {
    const row = document.querySelector(`aside [data-path="${CSS.escape(path)}"]`);
    row?.scrollIntoView({ block: "center" });
    return !!row;
  }, ROW_FRAMES);
}

/**
 * What the file tree lets the rest of the page do while it is drawn: ChangedTree sets each when
 * it mounts and clears it when it goes. Apart from the tree, so a key or the palette reaches it
 * without loading the tree's code.
 */
export const tree: {
  /** Opens the tree's filter box (/). */
  openSearch: (() => void) | null;
  /**
   * Brings `path`'s row into the middle of the tree, whatever hid it: the filter is cleared and
   * the folders above it opened. False when the tree doesn't hold the path.
   */
  reveal: ((path: string) => boolean) | null;
  /** Closes every folder of the tree, or opens them all. */
  fold: ((open: boolean) => void) | null;
} = { openSearch: null, reveal: null, fold: null };
