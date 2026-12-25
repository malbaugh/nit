import type { ReactNode } from "react";
import { DEFAULT_WIDTHS, ILayoutService } from "../../platform/layoutService";
import { useStore } from "../../platform/state";
import { useService } from "../../platform/useService";
import { Resizer } from "../../ui/Resizer";

const SIDES = {
  left: { panel: "files", edge: "right", line: "shadow-hairline-r", name: "Files" },
  right: { panel: "outline", edge: "left", line: "shadow-hairline-l", name: "Beside the code" },
} as const;

/** A side pane: its width, the line against the code, and the edge that is dragged. */
export function PaneShell({ side, children }: { side: "left" | "right"; children: ReactNode }) {
  const layout = useService(ILayoutService);
  const { panel, edge, line, name } = SIDES[side];
  const width = useStore((s) => s.widths[panel]);
  return (
    <aside
      aria-label={name}
      className={`relative z-10 flex min-h-0 max-w-[36vw] shrink-0 flex-col bg-canvas max-[1099px]:max-w-[calc(100vw-48px)] ${line}`}
      style={{ width }}
    >
      <Resizer
        edge={edge}
        label={`Resize the ${side} pane`}
        value={width}
        min={240}
        max={layout.getMaxPanelWidth(panel)}
        onChange={(px) => layout.setPanelWidth(panel, px)}
        onReset={() => layout.setPanelWidth(panel, DEFAULT_WIDTHS[panel])}
      />
      {children}
    </aside>
  );
}
