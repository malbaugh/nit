import { useState } from "react";

/** How you keep the home's sidebar: the repositories you archived, and whether their list is folded. */
export type HomeChoices = { archived: string[]; folded: boolean };

const KEY = "nit.home";
const NONE: HomeChoices = { archived: [], folded: false };

/** What was kept, or nothing where it can't be read: storage turned off, or another version's shape. */
export function readChoices(storage: Pick<Storage, "getItem">): HomeChoices {
  try {
    const kept = JSON.parse(storage.getItem(KEY) ?? "null") as Partial<HomeChoices> | null;
    const archived = Array.isArray(kept?.archived) ? kept.archived.filter((r) => typeof r === "string") : [];
    return { archived, folded: kept?.folded === true };
  } catch {
    return NONE;
  }
}

/** Those choices, kept in this browser. A change starts from what is kept now: another tab may have made one. */
export function useHomeChoices() {
  const [choices, setChoices] = useState(() => readChoices(localStorage));
  const change = (make: (now: HomeChoices) => Partial<HomeChoices>) => {
    const now = readChoices(localStorage);
    const next = { ...now, ...make(now) };
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      // Full or turned off: the choice holds until the page is left.
    }
    setChoices(next);
  };
  return {
    ...choices,
    setArchived: (repo: string, isArchived: boolean) =>
      change(({ archived }) => ({ archived: [...archived.filter((r) => r !== repo), ...(isArchived ? [repo] : [])] })),
    bringAllBack: () => change(() => ({ archived: [] })),
    setFolded: (folded: boolean) => change(() => ({ folded })),
  };
}
