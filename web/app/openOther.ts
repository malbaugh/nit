import { useState } from "react";
import { api } from "../platform/api";
import { reasonOf } from "../platform/errors";

/**
 * Opens another review of this repository in this window: a branch, a commit or a pull request.
 * `opening` is the one on its way, until the page leaves. `onFail` is told why, which one, and how to
 * try it again.
 */
export function useOpenOther(onFail: (why: string, target: string, again: () => void) => void) {
  const [opening, setOpening] = useState<string | null>(null);
  const open = async (target: string) => {
    if (opening) return;
    setOpening(target);
    try {
      const { id } = await api.openOther(target);
      location.assign(`/r/${id}/`);
    } catch (e) {
      setOpening(null);
      onFail(reasonOf(e), target, () => void open(target));
    }
  };
  return { opening, open };
}
