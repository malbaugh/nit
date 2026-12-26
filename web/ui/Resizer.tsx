/**
 * Drag handle on a panel's inner edge. Drag or arrow keys resize; double-click resets.
 * `edge` is the side of the panel the handle sits on: at the bottom, it sets a height.
 */
export function Resizer({
  edge,
  value,
  min,
  max,
  onChange,
  onReset,
  label,
}: {
  edge: "left" | "right" | "bottom";
  value: number;
  min: number;
  max: number;
  onChange: (px: number) => void;
  onReset: () => void;
  label: string;
}) {
  const clamp = (v: number) => Math.min(max, Math.max(min, v));
  const sign = edge === "left" ? -1 : 1;
  const isBottom = edge === "bottom";
  const [less, more] = isBottom ? ["ArrowUp", "ArrowDown"] : ["ArrowLeft", "ArrowRight"];
  return (
    // biome-ignore lint/a11y/useSemanticElements: a focusable splitter needs the separator role on a div
    <div
      role="separator"
      aria-orientation={isBottom ? "horizontal" : "vertical"}
      aria-label={label}
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      onDoubleClick={onReset}
      onKeyDown={(e) => {
        const step = e.shiftKey ? 48 : 16;
        if (e.key === less) onChange(clamp(value - step * sign));
        else if (e.key === more) onChange(clamp(value + step * sign));
        else return;
        e.preventDefault();
        e.stopPropagation();
      }}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        const at = (p: { clientX: number; clientY: number }) => (isBottom ? p.clientY : p.clientX);
        const start = at(e);
        const size = value;
        const move = (m: PointerEvent) => onChange(clamp(size + (at(m) - start) * sign));
        const up = () => {
          el.removeEventListener("pointermove", move);
          el.removeEventListener("pointerup", up);
          el.removeEventListener("pointercancel", up);
        };
        el.addEventListener("pointermove", move);
        el.addEventListener("pointerup", up);
        el.addEventListener("pointercancel", up);
      }}
      className={`group/resizer absolute z-10 outline-none ${
        isBottom
          ? "inset-x-0 -bottom-1 h-2 cursor-row-resize"
          : `top-0 bottom-0 w-2 cursor-col-resize ${edge === "right" ? "-right-1" : "-left-1"}`
      }`}
    >
      <span
        className={`absolute bg-transparent group-hover/resizer:bg-accent group-focus-visible/resizer:bg-accent group-active/resizer:bg-accent ${
          isBottom ? "inset-x-0 top-0.75 h-px" : "inset-y-0 left-0.75 w-px"
        }`}
      />
    </div>
  );
}
