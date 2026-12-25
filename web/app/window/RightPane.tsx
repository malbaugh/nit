import { AgentPane } from "../../ai/AgentPanel";
import { CommentsPane } from "../../conversation/ReviewSheet";
import { isRightPaneShown, pageOf, paneOf, showPane } from "../../conversation/sheets";
import { useStore } from "../../platform/state";
import { OutlinePanel } from "../../review/outline/Outline";
import { PaneHeader } from "../../ui/Tabs";
import { PaneShell } from "./PaneShell";
import { SIDE_VIEWS } from "./panes";

export const useRightPaneShown = () => useStore(isRightPaneShown);

/** What goes with the code: this file's symbols, the review's comments, and AI. */
export function RightPane() {
  const pane = useStore(paneOf);
  const hasFile = useStore((s) => pageOf(s) === "files" && (s.files.length > 0 || s.browse !== null));
  const comments = useStore((s) => {
    const threads = s.github?.status === "ready" ? s.github.threads.filter((t) => !t.resolved).length : 0;
    return threads + s.drafts.filter((d) => !d.proposal).length;
  });
  const views = SIDE_VIEWS.map((v) => (v.value === "comments" ? { ...v, count: comments } : v));
  return (
    <PaneShell side="right">
      <PaneHeader
        label="What is beside the code"
        value={pane}
        onChange={showPane}
        options={hasFile ? views : views.slice(1)}
      />
      {pane === "comments" ? <CommentsPane /> : pane === "ai" ? <AgentPane /> : <OutlinePanel />}
    </PaneShell>
  );
}
