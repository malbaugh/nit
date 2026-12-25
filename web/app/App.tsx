import { CatchBoundary } from "@tanstack/react-router";
import { lazy, Suspense, useEffect } from "react";
import { SignInDialog } from "../ai/SignIn";
import { disposableInterval } from "../base/async";
import { Shortcuts } from "../commands/keyboard";
import { Palette } from "../commands/Palette";
import { ShortcutsSheet } from "../commands/ShortcutsSheet";
import { Overview } from "../conversation/PullRequest";
import { isRightPaneShown, pageOf } from "../conversation/sheets";
import { IConnectionService } from "../platform/connectionService";
import { reasonOf } from "../platform/errors";
import { IGitHubService } from "../platform/gitHubService";
import { isFilesPanelShown } from "../platform/layoutService";
import { ILicenseService } from "../platform/licenseService";
import { ILiveService } from "../platform/liveService";
import { currentFileOf, IReviewService } from "../platform/reviewService";
import { getState, useStore } from "../platform/state";
import { IUpdateService } from "../platform/updateService";
import { useService } from "../platform/useService";
import { ChangesPane } from "../review/ChangesPane";
import { DiffPane } from "../review/DiffPane";
import { FilePane } from "../review/FilePane";
import { FocusRail } from "../review/Focus";
import { HoverCard } from "../review/HoverCard";
import { CodeProviders } from "../review/pool";
import { useFindMarks } from "../search/marks";
import { SettingsDialog } from "../settings/SettingsEntry";
import { AllReviews, EmptyState, Reload } from "../ui/EmptyState";
import { WarningCircle } from "../ui/icons";
import { basename } from "../ui/paths";
import { Overlay } from "./Overlay";
import { StartList } from "./StartList";
import { Stopped } from "./Stopped";
import { tabTitle } from "./title";
import { Commits } from "./window/Commits";
import { LeftPane } from "./window/LeftPane";
import { LoadingFrame } from "./window/LoadingFrame";
import { RightPane } from "./window/RightPane";
import { StatusBar } from "./window/StatusBar";
import { TitleBar } from "./window/TitleBar";

/** How often the pull request is asked about while the tab is visible. */
const GITHUB_POLL_MS = 60_000;

/** What stands in for the code when drawing it broke. */
function BrokenPane({ error }: { error: unknown }) {
  const name = useStore((s) => currentFileOf(s)?.name);
  return (
    <div className="min-w-0 flex-1">
      <EmptyState
        icon={<WarningCircle />}
        title={name ? `nit couldn't show ${basename(name)}` : "nit couldn't show this"}
        body={`The rest of the review still works. (${reasonOf(error)})`}
        actions={<Reload />}
      />
    </div>
  );
}

// Shown only while a merge has conflicts, so its code loads when it first opens, not with every review.
const ConflictsPane = lazy(() =>
  import("../review/conflicts/ConflictsPane").then((m) => ({ default: m.ConflictsPane })),
);

/** A review in one window: a title bar, the files, the page you are on, what goes with it, a status bar. */
export function App() {
  return (
    <CodeProviders>
      <Review />
      {/* Beside the review, not in it: opened by the address, it is there before the review is, and stays as that comes in. */}
      <SettingsDialog />
    </CodeProviders>
  );
}

function Review() {
  const review = useService(IReviewService);
  const live = useService(ILiveService);
  const gitHub = useService(IGitHubService);
  const license = useService(ILicenseService);
  const updates = useService(IUpdateService);
  const nitConnection = useService(IConnectionService);
  const hasData = useStore((s) => s.data !== null);
  const error = useStore((s) => s.error);
  const count = useStore((s) => s.files.length);
  const narrow = useStore((s) => s.narrow);
  const files = useStore(isFilesPanelShown);
  const right = useStore(isRightPaneShown);
  const page = useStore(pageOf);
  const browsing = useStore((s) => s.browse !== null);
  const view = useStore((s) => s.view);
  const focus = useStore((s) => s.focusMode);
  // What the pane draws: another file, or the same one read again, is tried afresh.
  const pane = useStore((s) => `${s.rev}:${currentFileOf(s)?.name}:${s.view}:${s.browse?.path}:${pageOf(s)}`);
  useFindMarks();
  const title = useStore((s) => tabTitle(s.data, s.github?.status === "ready" ? s.github.pr : null));
  useEffect(() => {
    document.title = title;
  }, [title]);

  useEffect(() => {
    void license.loadLicense();
    // An update under way, or one just done: the server's to say, on every load.
    void updates.loadStatus();
    const connection = live.connect();
    // Threads refresh every minute while the tab is visible (and when you come back to it).
    const poll = disposableInterval(
      () => document.visibilityState === "visible" && void gitHub.loadPullRequest(),
      GITHUB_POLL_MS,
    );
    // Coming back to the tab, or nit to the page, picks up edits made in the editor or by an agent.
    const reload = () => {
      // Not while a suggestion is typed into the diff: a reload would swap the file under the editor.
      if (getState().editing === null && !getState().suggesting) void review.loadReview({ quiet: true });
    };
    const onVisible = () => {
      if (document.visibilityState !== "visible") return;
      reload();
      void gitHub.loadPullRequest();
    };
    document.addEventListener("visibilitychange", onVisible);
    const returned = nitConnection.onDidReturn(onVisible);
    const missed = live.onDidMissChange(reload);
    return () => {
      poll.dispose();
      returned.dispose();
      missed.dispose();
      document.removeEventListener("visibilitychange", onVisible);
      connection.dispose();
    };
  }, [review.loadReview, gitHub.loadPullRequest, license.loadLicense, live, nitConnection, updates]);

  if (error && !hasData)
    return error.isStopped ? (
      <Stopped />
    ) : (
      <EmptyState
        icon={<WarningCircle />}
        title="This review didn't open"
        body={error.message}
        actions={
          <>
            <AllReviews tone="primary" />
            <Reload tone="secondary" />
          </>
        }
      />
    );
  if (!hasData) return <LoadingFrame />;
  // A merge stopped on conflicts takes the whole page: its own file list, no outline.
  if (view === "conflicts")
    return (
      <div className="flex h-full">
        <Suspense fallback={null}>
          <ConflictsPane />
        </Suspense>
        <Shortcuts />
        <Palette />
        <ShortcutsSheet />
      </div>
    );
  return (
    <div className="flex h-full flex-col">
      {focus ? null : <TitleBar />}
      <div className="flex min-h-0 flex-1">
        {focus ? <FocusRail /> : null}
        {files && !narrow ? <LeftPane /> : null}
        {/* A file that can't be drawn leaves the rest of the review: another file, your comments. */}
        <CatchBoundary getResetKey={() => pane} errorComponent={BrokenPane}>
          {page === "overview" ? (
            <Overview />
          ) : page === "commits" ? (
            <Commits />
          ) : browsing ? (
            <FilePane />
          ) : !count ? (
            <StartList />
          ) : view === "agent" ? (
            <ChangesPane />
          ) : (
            <DiffPane />
          )}
        </CatchBoundary>
        {right && !narrow ? <RightPane /> : null}
      </div>
      {focus ? null : <StatusBar />}
      {files && narrow ? (
        <Overlay side="left">
          <LeftPane />
        </Overlay>
      ) : null}
      {right && narrow ? (
        <Overlay side="right">
          <RightPane />
        </Overlay>
      ) : null}
      <Shortcuts />
      <Palette />
      <HoverCard />
      <SignInDialog />
      <ShortcutsSheet />
    </div>
  );
}
