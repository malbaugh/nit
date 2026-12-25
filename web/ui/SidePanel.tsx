import { Dialog } from "@base-ui/react/dialog";
import { type ReactNode, useRef } from "react";

/**
 * A panel over the review, in from the right edge: the review sheet, the pull request, AI.
 *
 * It comes in and leaves quickly, and both are plain state, so a click or a key made
 * while it moves is taken. It was a swipe sheet whose travel took half a second each way and
 * couldn't be interrupted: a click meanwhile was lost, and told to close while still coming in
 * it stayed over the page, unseen, taking every click after.
 */
export function SidePanel({
  open,
  onOpenChange,
  width,
  children,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Its width at the widest, as a class (`w-[460px]`): a narrow window keeps 40px of the page. */
  width: string;
  children: ReactNode;
}) {
  const popup = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Backdrop className="veil fixed inset-0 z-50 [--veil-in:220ms] [--veil-out:160ms]" />
        {/* The panel itself takes the focus: on its Close button, a hint would open over it. */}
        <Dialog.Popup
          data-modal
          ref={popup}
          initialFocus={popup}
          className={`fixed inset-y-0 right-0 z-50 box-border flex ${width} max-w-[calc(100vw-40px)] flex-col overflow-hidden rounded-l-window bg-overlay shadow-modal outline-none sheet`}
        >
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

SidePanel.Title = Dialog.Title;
SidePanel.Description = Dialog.Description;

/** The part of a panel that scrolls, between a header and a footer that stay. */
export const SidePanelBody = ({ className = "", children }: { className?: string; children: ReactNode }) => (
  <div className="min-h-0 flex-1 scrolls">
    <div className={`box-border w-full min-w-0 ${className}`}>{children}</div>
  </div>
);
