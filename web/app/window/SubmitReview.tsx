import { Popover } from "@base-ui/react/popover";
import type { ComponentProps } from "react";
import { Decision, MyReviewLine, ReviewSubmit, ShowPending, usePendingCount } from "../../conversation/ReviewSubmit";
import { lastSeen } from "../../platform/lastSeen";
import { setState, useStore } from "../../platform/state";
import { Button } from "../../ui/Button";
import { Send } from "../../ui/icons";
import { POPUP } from "../../ui/Menu";
import { Tooltip } from "../../ui/Tooltip";

/** The button itself: what it does, and how many comments go with it. */
function Face({ pending, ...props }: { pending: number } & Omit<ComponentProps<typeof Button>, "children">) {
  return (
    <Button {...props} tone="primary">
      <Send width={14} height={14} className="hidden @max-2xl/title:block" />
      <span className="@max-2xl/title:sr-only">Submit review</span>
      {pending ? (
        <span className="-mr-1 flex h-4 min-w-4 items-center justify-center rounded-chip bg-on-accent/20 px-1 text-micro tabular-nums">
          {pending}
        </span>
      ) : null}
    </Button>
  );
}

/** Ends a review: the summary, the verdict and Submit, in a box that hangs from its button and covers no page. */
export function SubmitReview() {
  const gh = useStore((s) => (s.github?.status === "ready" ? s.github : null));
  const open = useStore((s) => s.submitOpen);
  const pending = usePendingCount();
  const isAwaited = useStore((s) => (s.data ? !s.github && !!s.data.web?.pr : !lastSeen));
  // Its pull request is on the way: the place is kept, so the tools beside it don't move for it.
  // Nor is it drawn before the review it ends, the first time that is opened.
  if (!gh || isAwaited) return isAwaited ? <Face pending={pending} className="invisible" disabled /> : null;
  return (
    <Popover.Root open={open} onOpenChange={(submitOpen) => setState({ submitOpen })}>
      <Tooltip label="Your summary, verdict and pending comments" keys="Mod+Shift+Enter">
        <Popover.Trigger render={(props) => <Face {...props} pending={pending} />} />
      </Tooltip>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-50">
          <Popover.Popup className={`${POPUP} w-[min(380px,calc(100vw-16px))] p-3`}>
            <div className="mb-2 flex h-6 items-center justify-between gap-2">
              <Popover.Title className="text-body font-medium text-ink">Submit review</Popover.Title>
              <Decision gh={gh} />
            </div>
            {gh.myReview ? (
              <div className="mb-2">
                <MyReviewLine gh={gh} />
              </div>
            ) : null}
            <ReviewSubmit gh={gh} pending={<ShowPending />} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
