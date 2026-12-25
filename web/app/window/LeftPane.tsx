import { lazy, Suspense } from "react";
import { INavigationService } from "../../platform/navigationService";
import { setState, useStore } from "../../platform/state";
import { useService } from "../../platform/useService";
import { ChangedFiles } from "../../review/files/FileList";
import { SearchList } from "../../search/Search";
import { EmptyLine } from "../../ui/EmptyState";
import { PaneHeader } from "../../ui/Tabs";
import { PaneShell } from "./PaneShell";
import { FILE_VIEWS, type FilesView } from "./panes";

// Loaded once you ask for it. Search is there from the start: what you type right after opening it
// has to land in its field, not in the page's shortcuts.
const AllFiles = lazy(() => import("../../review/files/AllFiles").then((m) => ({ default: m.AllFiles })));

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
