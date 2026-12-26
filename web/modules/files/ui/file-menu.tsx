import { detectPlatform } from "@tanstack/react-hotkeys";
import { IDraftsService } from "~/modules/comments/drafts-service";
import { fileIndexOf } from "~/modules/review/patch-files";
import { IReviewService } from "~/modules/review/review-service";
import { IViewedService } from "~/modules/review/viewed-service";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import { fileLink, hostName } from "~/shared/services/host-links";
import { IClipboardService, INotificationService } from "~/shared/services/notification-service";
import type { ServiceAccessor } from "~/shared/state/service";
import { getState, readyGitHub } from "~/shared/state/state";
import { ChatPlusIn, CheckCircle, Copy, FolderOpen, Link, OpenNewWindow, Page } from "~/ui/icons";
import type { MenuItem } from "~/ui/Menu";

/** A row of a menu that does something (not a separator). */
export type MenuAction = Extract<MenuItem, { run: () => void }>;

/** Shows a row's file or folder in the system's file manager, named as that system names it. */
export function inFileManager(path: string, services: ServiceAccessor): MenuAction {
  return {
    label: detectPlatform() === "mac" ? "Reveal in Finder" : "Open in file manager",
    icon: <FolderOpen />,
    run: () =>
      void api
        .reveal(path)
        .catch((e: unknown) =>
          services.get(INotificationService).error("Couldn't open the file manager", { why: reasonOf(e) }),
        ),
  };
}

/** A changed file's actions, for its row in the tree or in the reading order. */
export function fileMenu(path: string, services: ServiceAccessor): MenuItem[] | null {
  const s = getState();
  const index = fileIndexOf(s.files, path);
  if (index === -1) return null;
  const open = () => services.get(IReviewService).openFile(index);
  const viewed = s.viewed.has(path);
  return [
    { label: "Open", icon: <Page />, run: open },
    {
      label: viewed ? "Mark as not viewed" : "Mark as viewed",
      icon: <CheckCircle />,
      run: () => services.get(IViewedService).markViewed([path], !viewed),
    },
    {
      label: "Comment on file",
      icon: <ChatPlusIn />,
      action: "comment-file",
      run: () => {
        open();
        services.get(IDraftsService).startFileComment();
      },
    },
    null,
    ...pathActions(path, services),
  ];
}

/** What is done with a file's path, wherever it is shown: copy it, find it, and its page on the host. */
export function pathActions(path: string, services: ServiceAccessor): MenuAction[] {
  const s = getState();
  // By the origin's address, so it needs no sign-in: at the pull request's head when known.
  const host = s.data?.web ?? null;
  const link = host && fileLink(host, path, undefined, readyGitHub(s)?.pr.headSha ?? host.commit);
  const on = host ? hostName(host) : "";
  return [
    { label: "Copy path", icon: <Copy />, run: () => services.get(IClipboardService).copy(path, "the path") },
    inFileManager(path, services),
    ...(link
      ? [
          {
            label: `Copy ${on} link`,
            icon: <Link />,
            run: () => services.get(IClipboardService).copy(link, `the ${on} link`),
          },
          {
            label: `Open on ${on}`,
            icon: <OpenNewWindow />,
            run: () => void window.open(link, "_blank", "noopener"),
          },
        ]
      : []),
  ];
}
