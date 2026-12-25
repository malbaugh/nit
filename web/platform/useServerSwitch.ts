import { useEffect, useState } from "react";
import { api, type IntelProvider } from "./api";
import { reasonOf } from "./errors";
import { INotificationService } from "./notificationService";
import { useService } from "./useService";

/** A record without one key. */
const without = <T>(record: Record<string, T>, key: string) => {
  const rest = { ...record };
  delete rest[key];
  return rest;
};

/**
 * Turning a language server on or off, and installing one, for the outline's status and Settings →
 * Languages: the switch moves at once and the server's answer follows. A refusal puts the switch
 * back where the server has it. That, and an install you started here that fails, are said in a
 * toast, with Try again. `providers` is what `refetch` brings.
 */
export function useServerSwitch(
  providers: readonly IntelProvider[] | undefined,
  refetch: () => Promise<unknown>,
  review?: string | null,
) {
  const notifications = useService(INotificationService);
  const [flipped, setFlipped] = useState<Record<string, boolean>>({});
  // The installs started here, each until it ends.
  const [started, setStarted] = useState<Record<string, true>>({});

  const sayFailed = (p: IntelProvider, why: string) =>
    notifications.error(notInstalled(p), { why, again: () => void install(p) });

  const flip = async (p: IntelProvider, on: boolean) => {
    if (p.id in flipped) return;
    setFlipped((f) => ({ ...f, [p.id]: on }));
    try {
      await api.intelSwitch(p.id, on, review);
      await refetch();
    } catch (e) {
      notifications.error(`Couldn't turn ${on ? "on" : "off"} the ${p.name} server`, {
        why: reasonOf(e),
        again: () => void flip(p, on),
      });
    }
    setFlipped((f) => without(f, p.id));
  };
  const install = async (p: IntelProvider) => {
    notifications.retractError(notInstalled(p));
    try {
      await api.intelInstall(p.id, review);
      await refetch();
      setStarted((s) => ({ ...s, [p.id]: true }));
    } catch (e) {
      sayFailed(p, reasonOf(e));
    }
  };

  const ended = providers?.find((p) => started[p.id] && p.state !== "installing");
  useEffect(() => {
    if (!ended) return;
    setStarted((s) => without(s, ended.id));
    if (ended.installFailed) sayFailed(ended, ended.installFailed);
  });
  return { flipped, flip, install };
}

const notInstalled = (p: IntelProvider) => `Couldn't set up the ${p.name} server`;
