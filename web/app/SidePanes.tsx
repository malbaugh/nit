import { lazyRouteComponent } from "@tanstack/react-router";
import { type ReactNode, Suspense } from "react";
import { AgentPane } from "~/modules/ai/ui/AgentPanel";
import { CommentsPane } from "~/modules/comments/ui/ReviewSheet";
import { ChangedFiles } from "~/modules/files/ui/FileList";
import { PeoplePane } from "~/modules/people/ui/People";
import { INavigationService } from "~/modules/review/navigation-service";
import { SearchList } from "~/modules/search/ui/Search";
import { OutlinePanel } from "~/modules/symbols/ui/Outline";
import { DEFAULT_WIDTHS, ILayoutService } from "~/shared/services/layout-service";
import { isRightPaneShown, type Pane, pageOf, paneOf, showPane } from "~/shared/sheets";
import { useService } from "~/shared/state/service";
import { setState, useStore } from "~/shared/state/state";
import { EmptyLine } from "~/ui/EmptyState";
import { ChatLines, CodeBracketsSquare, FolderOpen, GitCompare, Search, Sparks, Users } from "~/ui/icons";
import { Resizer } from "~/ui/Resizer";
import { PaneHeader } from "~/ui/Tabs";

/** What the left pane lists. */
export type FilesView = "changed" | "all" | "search";

export const FILE_VIEWS: { value: FilesView; label: string; icon: React.ReactNode; keys?: string }[] = [
  { value: "changed", label: "Changed files", icon: <GitCompare /> },
  { value: "all", label: "All files", icon: <FolderOpen /> },
  { value: "search", label: "Search", icon: <Search />, keys: "Mod+Shift+f" },
];

export const SIDE_VIEWS: { value: Pane; label: string; icon: React.ReactNode }[] = [
  { value: "outline", label: "Outline", icon: <CodeBracketsSquare /> },
  { value: "comments", label: "Comments", icon: <ChatLines /> },
  { value: "ai", label: "AI", icon: <Sparks /> },
  { value: "people", label: "People", icon: <Users /> },
];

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

// Loaded once you ask for it. Search is there from the start: what you type right after opening it
// has to land in its field, not in the page's shortcuts.
export const AllFiles = lazyRouteComponent(() => import("~/modules/files/ui/AllFiles"), "AllFiles");

/** Where to go: the files that changed, every file, or a search of them. */
export function LeftPane() {
  const navigation = useService(INavigationService);
  const none = useStore((s) => s.files.length === 0);
  const view = useStore(
    (s): FilesView => (s.searchOpen ? "search" : (s.fileScope ?? (s.files.length ? "changed" : "all"))),
  );
  const show = (to: FilesView) => {
    if (to === "search") return navigation.openSearch();
    setState({ fileScope: to, searchOpen: false });
  };
  return (
    <PaneShell side="left">
      <PaneHeader label="Which files" value={view} onChange={show} options={FILE_VIEWS} />
      <Suspense fallback={null}>
        {view === "search" ? (
          <SearchList />
        ) : view === "all" ? (
          <AllFiles />
        ) : none ? (
          <EmptyLine className="px-3 pt-3">Nothing changed yet. New edits and commits show here.</EmptyLine>
        ) : (
          <ChangedFiles />
        )}
      </Suspense>
    </PaneShell>
  );
}

export const useRightPaneShown = () => useStore(isRightPaneShown);

/** What goes with the code: this file's symbols, the review's comments, AI, and who knows the code. */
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
      {pane === "comments" ? (
        <CommentsPane />
      ) : pane === "ai" ? (
        <AgentPane />
      ) : pane === "people" ? (
        <PeoplePane />
      ) : (
        <OutlinePanel />
      )}
    </PaneShell>
  );
}

/**
 * A side panel in a narrow window: over the code, against its own edge, with the rest dimmed.
 * A click on the dimmed part or Esc closes it; it opens with no animation, from a key.
 */
export function Overlay({ side, children }: { side: "left" | "right"; children: ReactNode }) {
  return (
    <div className={`fixed inset-0 z-40 flex ${side === "right" ? "justify-end" : ""}`}>
      <button
        type="button"
        tabIndex={-1}
        aria-label="Close the panel"
        onClick={() =>
          setState({
            overlay: null,
            ...(side === "right" ? { reviewOpen: false, agentOpen: false, peopleOpen: false } : {}),
          })
        }
        className="absolute inset-0 bg-(--veil)"
      />
      <div className="relative flex h-full shadow-modal">{children}</div>
    </div>
  );
}
