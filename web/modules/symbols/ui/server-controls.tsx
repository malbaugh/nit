import { Menu } from "@base-ui/react/menu";
import { settledWithin } from "~/shared/lib/async";
import { noop } from "~/shared/lib/lifecycle";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import type { IntelProvider } from "~/shared/server/nit";
import { IClipboardService, INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Copy, Download } from "~/ui/icons";
import { MENU_ICON, MENU_ITEM, POPUP } from "~/ui/Menu";
import { Tooltip } from "~/ui/Tooltip";
import { useWork } from "~/ui/use-work";

/**
 * For a language server that isn't installed: its command, to have nit run it or to copy. Nothing
 * for one nit has no command for.
 */
export function InstallMenu({
  server,
  onInstall,
  className,
}: {
  server: IntelProvider;
  onInstall: () => void;
  className: string;
}) {
  const clipboard = useService(IClipboardService);
  const command = server.install;
  if (!command) return null;
  return (
    <Menu.Root>
      <Tooltip side="top" label="Install">
        <Menu.Trigger
          aria-label={`Install the ${server.name} server`}
          className={`flex items-center justify-center rounded-control text-ink-3 outline-none active:scale-97 focus-visible:bg-selected focus-visible:text-ink hover:bg-hover hover:text-ink data-popup-open:bg-selected data-popup-open:text-ink ${className}`}
        >
          <Download width={14} height={14} />
        </Menu.Trigger>
      </Tooltip>
      <Menu.Portal>
        {/* Over the outline's popover, which it also opens from. */}
        <Menu.Positioner className="z-[60] outline-none" sideOffset={4} align="end" collisionPadding={8}>
          <Menu.Popup className={`${POPUP} max-w-[min(320px,var(--available-width))] min-w-[200px] p-1`}>
            <Menu.Group>
              <Menu.GroupLabel className="px-2 pt-1 pb-1.5 font-mono text-micro text-ink-3 wrap-anywhere">
                {command}
              </Menu.GroupLabel>
              <Menu.Item className={MENU_ITEM} onClick={onInstall}>
                <span className={MENU_ICON}>
                  <Download />
                </span>
                Install
              </Menu.Item>
              <Menu.Item className={MENU_ITEM} onClick={() => clipboard.copy(command, "the install command")}>
                <span className={MENU_ICON}>
                  <Copy />
                </span>
                Copy command
              </Menu.Item>
            </Menu.Group>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** How often an install under way is looked at. */
const LOOK_EVERY_MS = 1500;

/** What the server says now of every language server. */
export type ReadProviders = () => Promise<readonly IntelProvider[] | undefined>;

/** Installs a language server, and settles once it is there; fails with why it couldn't be. */
async function installed(id: string, read: ReadProviders, review?: string | null) {
  const look = async () => (await read())?.find((p) => p.id === id);
  await api.intelInstall(id, review);
  let now = await look();
  while (now?.state === "installing") {
    await settledWithin([new Promise(noop)], LOOK_EVERY_MS);
    now = await look();
  }
  if (now?.installFailed) throw new Error(now.installFailed);
}

/**
 * One language server's switch and its install, for the outline's status and Settings →
 * Languages: the switch moves at once and the server's answer follows. A refusal puts the switch
 * back where the server has it. That, and an install that fails, are said in a toast, with Try
 * again, though its row may be gone by then. `read` asks the server again.
 *
 * `turnOn`: a server that installs is turned on for the repository too. `saysWhy`: whether the row
 * is there to say why an install failed, so that no toast has to.
 */
export function useServerSwitch(p: IntelProvider, read: ReadProviders, review?: string | null) {
  const notifications = useService(INotificationService);
  const switching = useWork();
  const installing = useWork();

  const flip = (on: boolean) =>
    switching.start(
      async () => {
        try {
          await api.intelSwitch(p.id, on, review);
          await read();
        } catch (e) {
          notifications.error(`Couldn't turn ${on ? "on" : "off"} the ${p.name} server`, {
            why: reasonOf(e),
            again: () => flip(on),
          });
        }
      },
      on ? "on" : "off",
    );

  const install = ({ turnOn = false, saysWhy = () => false }: { turnOn?: boolean; saysWhy?: () => boolean } = {}) =>
    installing.start(async () => {
      const notInstalled = `Couldn't set up the ${p.name} server`;
      notifications.retractError(notInstalled);
      try {
        await installed(p.id, read, review);
      } catch (e) {
        const again = () => install({ turnOn, saysWhy });
        // A request nit refused leaves nothing on the row, so it is always said.
        const isOnRow = (await read())?.some((now) => now.id === p.id && now.installFailed);
        if (!isOnRow || !saysWhy()) notifications.error(notInstalled, { why: reasonOf(e), again });
        return;
      }
      if (turnOn) flip(true);
    });

  return { isOn: switching.isWorking ? switching.of === "on" : p.enabled, flip, install };
}
