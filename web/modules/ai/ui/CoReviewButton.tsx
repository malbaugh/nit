import { Menu } from "@base-ui/react/menu";
import { useState } from "react";
import { LENSES, type Lens } from "~/shared/server/types";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Button, EXPLAINED_OFF } from "~/ui/Button";
import { NavArrowDown, Sparks } from "~/ui/icons";
import { MENU_ITEM, POPUP } from "~/ui/Menu";
import { Chip } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";
import { usePending } from "~/ui/use-work";
import { IJobService } from "../job-service";
import { ILicenseService, useIsAiLocked } from "../license-service";

const CARET = "flex size-6 items-center justify-center rounded-r-control bg-surface text-ink-2 shadow-raised";

/**
 * Claude reads the whole diff and proposes comments; nothing posts until you accept it. The
 * caret beside it picks a focus for this one co-review: security, data, API, performance.
 */
export function CoReviewButton() {
  const jobs = useService(IJobService);
  const busy = useStore((s) => s.agent?.state === "running" || s.job?.state === "running");
  const reviewing = useStore((s) => s.job?.kind === "review" && s.job.state === "running");
  const reviewedBefore = useStore((s) => !!s.data?.coreview?.head);
  const gate = useProGate();
  // From the button or the menu (which closes at once), the request shows on the button while it is on its way.
  const [starting, start] = usePending(({ lens, scope }: { lens?: Lens; scope?: "new" | "all" }) =>
    gate(() => jobs.coreview(lens, scope)),
  );
  const [menuOpen, setMenuOpen] = useState(false);
  const caretOff = busy || starting;
  const why = reviewing
    ? "A co-review is running"
    : busy
      ? "AI does one job at a time: this one starts when the other ends or is stopped"
      : null;
  return (
    <span className="flex shrink-0 items-center">
      <Tooltip label={why ?? "AI reviews the diff and proposes comments for you to accept"} side="top">
        <Button
          tone="secondary"
          size="sm"
          disabled={busy}
          explained
          loading={starting}
          className="rounded-r-none"
          onClick={() => start({})}
        >
          <Sparks width={14} height={14} /> {reviewing ? "Reviewing…" : "Co-review"}
          <ProChip />
        </Button>
      </Tooltip>
      {/* One menu, kept mounted: swapped for another element while busy, the trigger the menu
          gives focus back to was gone, and focus fell to the page. Off, it opens nothing and its
          tooltip says why, in reach of the pointer and Tab. */}
      <Menu.Root open={menuOpen && !caretOff} onOpenChange={(open) => setMenuOpen(open && !caretOff)}>
        <Tooltip label={caretOff ? (why ?? "Starting the co-review") : "Co-review with a focus"} side="top">
          <Menu.Trigger
            aria-disabled={caretOff || undefined}
            aria-label={
              caretOff ? `Co-review with a focus: ${why ?? "starting the co-review"}` : "Co-review with a focus"
            }
            className={`${CARET} ${caretOff ? EXPLAINED_OFF : "hover:wash-hover hover:text-ink data-popup-open:wash-pressed"}`}
          >
            <NavArrowDown width={12} height={12} />
          </Menu.Trigger>
        </Tooltip>
        <Menu.Portal>
          {/* Above the sheet it opens in, which is z-50 too. */}
          <Menu.Positioner className="z-[60] outline-none" side="top" align="end" sideOffset={4}>
            <Menu.Popup className={`${POPUP} min-w-[200px] p-1`}>
              <div className="px-2 pt-1 pb-1.5 text-caption text-ink-3">Co-review, looking hardest at</div>
              {LENSES.map((l) => (
                <Menu.Item key={l.id} className={MENU_ITEM} onClick={() => start({ lens: l.id })}>
                  {l.label}
                </Menu.Item>
              ))}
              {/* After a push, a co-review reads only the new commits; this reads all of it again. */}
              {reviewedBefore ? (
                <>
                  <Menu.Separator className="mx-1 my-1 h-px bg-line" />
                  <Menu.Item className={MENU_ITEM} onClick={() => start({ lens: "general", scope: "all" })}>
                    Everything again
                  </Menu.Item>
                </>
              ) : null}
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </span>
  );
}

/**
 * "Pro", beside the name of an AI feature while this nit is Community. The feature stays where it
 * is for anyone to find; using it opens nit Pro in Settings, which shows what it does.
 */
export function ProChip({ onPrimary = false }: { onPrimary?: boolean }) {
  return useIsAiLocked() ? (
    <Chip tone="accent" className={onPrimary ? "bg-on-go/20! text-on-go!" : ""}>
      Pro
    </Chip>
  ) : null;
}

/**
 * Runs an AI feature; while this nit is Community, opens nit Pro in Settings instead, as its command does.
 * It returns what `run` returns: a button handed the request's promise shows it under way.
 */
export function useProGate() {
  const license = useService(ILicenseService);
  return <T,>(run: () => T): T | undefined => {
    if (!license.isAiLocked) return run();
    license.openProSettings();
    return undefined;
  };
}
