import { Menu } from "@base-ui/react/menu";
import { type ReactNode, useState } from "react";
import { IJobService } from "~/modules/ai/job-service";
import { useIsAiLocked } from "~/modules/ai/license-service";
import { useProGate } from "~/modules/ai/ui/CoReviewButton";
import { listedOf } from "~/modules/review/viewed-service";
import { ASIDE } from "~/modules/settings/settings-defs";
import type { Prefs } from "~/shared/server/wire";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { isAiBusy, useStore } from "~/shared/state/state";
import { IconButton } from "~/ui/Button";
import {
  ArrowsInLineVertical,
  ArrowsOutLineVertical,
  Check,
  EyeClosed,
  NumberedListLeft,
  Refresh,
  Sparks,
} from "~/ui/icons";
import { MENU_ITEM, POPUP } from "~/ui/Menu";
import { Tooltip } from "~/ui/Tooltip";
import { usePending } from "~/ui/use-work";
import { tree } from "../reveal";
import { ChangedTree } from "./ChangedTree";
import { GuideList } from "./Guide";

/** The kinds Settings sets aside, with whitespace changes beside them, viewed files last. */
const HIDE: { pref: keyof Prefs; label: string; category?: string }[] = [
  ...ASIDE.filter((a) => a.key !== "hideViewed").map((a) => ({ pref: a.key, label: a.label, category: a.category })),
  { pref: "hideWhitespace", label: "Whitespace changes", category: "formatting" },
  ...ASIDE.filter((a) => a.key === "hideViewed").map((a) => ({ pref: a.key, label: a.label })),
];

/** Closes every folder of the tree, then opens them all again. */
export function FoldButton({ startsClosed = false }: { startsClosed?: boolean }) {
  const [closed, setClosed] = useState(startsClosed);
  return (
    <IconButton
      size="sm"
      label={closed ? "Expand all folders" : "Collapse all folders"}
      onClick={() => {
        tree.fold?.(closed);
        setClosed(!closed);
      }}
    >
      {closed ? <ArrowsOutLineVertical /> : <ArrowsInLineVertical />}
    </IconButton>
  );
}

/** What the button does as things are, or what it waits for. */
function guideLabel({
  ordering,
  has,
  on,
  busy,
  locked,
}: Record<"ordering" | "has" | "on" | "busy" | "locked", boolean>) {
  if (ordering) return "AI is ordering the files";
  if (has) return on ? "Show the files as a tree" : "Show the suggested reading order";
  if (busy) return "AI is working on this review. Ask for a reading order when it's done.";
  return locked ? "Ask AI for a reading order · nit Pro" : "Ask AI for a reading order";
}

/** Claude's reading order: asks for one, then switches between it and the tree. */
function GuideButton() {
  const jobs = useService(IJobService);
  const preferences = useService(IPreferencesService);
  const has = useStore((s) => !!s.data?.guide);
  const on = useStore((s) => s.prefs.guided && !!s.data?.guide);
  const busy = useStore(isAiBusy);
  const ordering = useStore((s) => s.job?.state === "running" && s.job.kind === "guide");
  // Community: the button stays, says it is Pro's, and opens nit Pro in Settings.
  const locked = useIsAiLocked();
  const gate = useProGate();
  // The request shows here while it is on its way; the job it starts shows in the list's foot.
  const [asking, ask] = usePending(() => gate(() => jobs.guide()));
  const label = guideLabel({ ordering, has, on, busy, locked });
  const again = busy
    ? "AI is working on this review. Make the order again when it's done."
    : "Make the reading order again";
  const off = !has && busy;
  return (
    <>
      {/* An order kept from before puts files changed in since at its end: this asks for a new one. */}
      {on && !ordering ? (
        <IconButton size="sm" label={again} disabled={busy} explained loading={asking} onClick={ask}>
          <Refresh />
        </IconButton>
      ) : null}
      <IconButton
        size="sm"
        label={label}
        disabled={off}
        explained
        loading={ordering || asking}
        aria-pressed={has ? on : undefined}
        className="aria-pressed:text-accent-ink"
        onClick={has ? () => preferences.updatePreferences({ guided: !on }) : ask}
      >
        {/* An order to switch to; before there is one, the button asks the AI for it. */}
        {has ? <NumberedListLeft /> : <Sparks />}
      </IconButton>
    </>
  );
}

/**
 * Sets aside what isn't the change itself: lockfiles, generated code, snapshots (as
 * .gitattributes or convention says), tests, docs, and the files you've already viewed.
 */
function HideMenu({ hidden }: { hidden: number }) {
  const preferences = useService(IPreferencesService);
  const prefs = useStore((s) => s.prefs);
  const categories = useStore((s) => s.categories);
  // The same files the progress counts: viewed marks on paths no longer in the change aren't.
  const viewed = useStore((s) => listedOf(s).viewed);
  const count = (c?: string) => (c ? Object.values(categories).filter((x) => x === c).length : viewed);
  return (
    <Menu.Root>
      <Tooltip label={hidden ? `Hide files: ${hidden} hidden` : "Hide files"}>
        <Menu.Trigger
          className="relative flex size-6 shrink-0 items-center justify-center rounded-control text-ink-2 hover:bg-hover hover:text-ink active:scale-97 data-popup-open:bg-selected"
          aria-label={hidden ? `Hide files, ${hidden} hidden` : "Hide files"}
        >
          <EyeClosed width={14} height={14} />
          {hidden ? <span className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-accent-solid" /> : null}
        </Menu.Trigger>
      </Tooltip>
      <Menu.Portal>
        <Menu.Positioner className="z-50 outline-none" sideOffset={4} align="end">
          <Menu.Popup className={`${POPUP} min-w-[210px] p-1`}>
            <div className="px-2 pt-1 pb-1.5 text-caption text-ink-3">Hide</div>
            {HIDE.map((h) => (
              <Menu.CheckboxItem
                key={h.pref}
                checked={!!prefs[h.pref]}
                onCheckedChange={(on) => preferences.updatePreferences({ [h.pref]: on })}
                closeOnClick={false}
                className={MENU_ITEM}
              >
                <span className="flex size-4 shrink-0 items-center justify-center text-accent-ink">
                  <Menu.CheckboxItemIndicator>
                    <Check width={14} height={14} />
                  </Menu.CheckboxItemIndicator>
                </span>
                <span className="flex-1">{h.label}</span>
                <span className="text-caption text-ink-3 tabular-nums">{count(h.category)}</span>
              </Menu.CheckboxItem>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** The buttons at the end of a tree's filter, over the room the filter leaves them. */
export const TreeTools = ({ children }: { children: ReactNode }) => (
  <div className="absolute top-2 right-2 z-10 flex h-7 items-center">{children}</div>
);

/** The files of the change: as a tree, or in the order AI suggests reading them. */
export function ChangedFiles() {
  const guided = useStore((s) => s.prefs.guided && !!s.data?.guide);
  const hidden = useStore((s) => listedOf(s).hidden);
  const tools = (
    <>
      <HideMenu hidden={hidden} />
      <GuideButton />
    </>
  );
  if (guided)
    return (
      <>
        <div className="flex h-9 shrink-0 items-center pr-2 pl-3 text-caption text-ink-3">
          Suggested reading order
          <span className="ml-auto flex items-center">{tools}</span>
        </div>
        <GuideList />
      </>
    );
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <ChangedTree />
      <TreeTools>
        <FoldButton />
        {tools}
      </TreeTools>
    </div>
  );
}
