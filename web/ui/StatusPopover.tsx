import { Popover } from "@base-ui/react/popover";
import type { ReactNode } from "react";
import { POPUP } from "./Menu";

/** What a status bar item opens: above the bar, at its right end, kept on screen. */
export function StatusPopup({ className, children }: { className: string; children: ReactNode }) {
  return (
    <Popover.Portal>
      <Popover.Positioner side="top" align="end" sideOffset={6} collisionPadding={8} className="z-50">
        <Popover.Popup className={`${className} ${POPUP}`}>{children}</Popover.Popup>
      </Popover.Positioner>
    </Popover.Portal>
  );
}

export const PopupTitle = ({ className = "", children }: { className?: string; children: ReactNode }) => (
  <Popover.Title className={`text-body font-medium text-ink ${className}`}>{children}</Popover.Title>
);

export const PopupDetail = ({ children }: { children: ReactNode }) => (
  <Popover.Description className="mt-0.5 text-caption text-pretty wrap-anywhere text-ink-2">
    {children}
  </Popover.Description>
);

/** The popup's buttons, at its right end. */
export const PopupActions = ({ children }: { children: ReactNode }) => (
  <div className="mt-3 flex items-center justify-end gap-1.5">{children}</div>
);

/** A title, what it means, and the ways on. */
export function PopupCard({
  title,
  detail,
  className,
  children,
}: {
  title: ReactNode;
  detail: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={className}>
      <PopupTitle>{title}</PopupTitle>
      <PopupDetail>{detail}</PopupDetail>
      <PopupActions>{children}</PopupActions>
    </div>
  );
}
