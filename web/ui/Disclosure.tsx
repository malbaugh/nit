import { NavArrowRight } from "./icons";

/** The arrow of something that opens in place: it points right, and turns down once open. */
export const Disclosure = ({ open, className = "" }: { open: boolean; className?: string }) => (
  <NavArrowRight
    width={12}
    height={12}
    data-open={open || undefined}
    className={`shrink-0 transition-transform duration-150 ease-in-out data-open:rotate-90 ${className}`}
  />
);
