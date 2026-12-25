import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { PullRequestButton } from "../../conversation/PullRequest";
import { type Page, pageOf, showPage, toggleRightPane } from "../../conversation/sheets";
import { baseName } from "../../platform/bases";
import { lastSeen } from "../../platform/lastSeen";
import { ILayoutService, isFilesPanelShown } from "../../platform/layoutService";
import { INavigationService } from "../../platform/navigationService";
import { commitsQuery } from "../../platform/query";
import { setState, useStore } from "../../platform/state";
import { useService } from "../../platform/useService";
import { BaseButton } from "../../review/files/BaseButton";
import { HomeLink } from "../../review/files/HomeLink";
import { StaleBar } from "../../review/StaleBar";
import { SettingsButton } from "../../settings/SettingsEntry";
import { IconButton } from "../../ui/IconButton";
import { Code, GitCommit, Page as PageIcon, Search, SidebarCollapse } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { Skeleton } from "../../ui/Spinner";
import { Tabs } from "../../ui/Tabs";
import { useRightPaneShown } from "./RightPane";
import { SubmitReview } from "./SubmitReview";

/**
 * The window's top: whose code this is, the pages of the review, and the one thing a review ends
 * with. It is the same on every page, so nothing in it moves as you go between them. What comes
 * before the tabs is as wide as the pane below it, so the first tab starts where the page does.
 * The first time a review is opened, what depends on its answer (how many files, whether there is
 * something to submit) isn't drawn before it: it would be drawn in one place and then in another.
 */
export function TitleBar() {
  const navigation = useService(INavigationService);
  const layout = useService(ILayoutService);
  const loading = useStore((s) => s.data === null);
  const unknown = loading && !lastSeen ? "invisible" : "";
  const branch = useStore((s) => s.data?.branch ?? lastSeen?.branch);
  const base = useStore((s) => s.data?.base ?? lastSeen?.base);
  // On the base itself there is one name to say, and it is the one to press for another base.
  const isOnBase = !!branch && branch === baseName(base ?? "");
  const count = useStore((s) => (s.data ? s.files.length : lastSeen?.files));
  const page = useStore(pageOf);
  const rev = useStore((s) => s.rev);
  const read = useQuery({ ...commitsQuery(rev), enabled: !loading, placeholderData: keepPreviousData }).data;
  // Until they are read, as many as you last saw, so the count doesn't pop in.
  const commits = read ? (read.own ? read.commits.length : undefined) : (lastSeen?.commits ?? undefined);
  const left = useStore(isFilesPanelShown);
  const beside = useStore((s) => (isFilesPanelShown(s) && !s.narrow ? s.widths.files : null));
  const right = useRightPaneShown();
  const go = (to: Page) => {
    showPage(to);
    if (to === "files") navigation.closeSearch();
  };
  return (
    <header className="@container/title relative z-20 flex h-10 shrink-0 items-center gap-2 bg-canvas pr-2 shadow-hairline-b">
      <div
        className="flex h-full min-w-0 shrink-0 items-center gap-2 pr-1.5 pl-2 @max-3xl/title:shrink"
        style={beside ? { width: beside, maxWidth: "36vw" } : { maxWidth: "50vw" }}
      >
        <HomeLink />
        <div className="flex min-w-0 flex-1 items-baseline gap-1.5">
          {isOnBase ? null : branch ? (
            <span className="min-w-0 truncate text-body font-medium text-ink" title={branch}>
              {branch}
            </span>
          ) : (
            <Skeleton className="coming w-28" />
          )}
          <span className={isOnBase ? "contents" : "contents @max-4xl/title:hidden"}>
            <BaseButton alone={isOnBase} />
          </span>
        </div>
        <PullRequestButton />
      </div>
      <span className={`-ml-2 flex shrink-0 ${unknown}`}>
        <Tabs
          label="Pages of the review"
          value={page}
          onChange={go}
          options={[
            { value: "overview", label: "Overview", icon: <PageIcon /> },
            { value: "files", label: "Files", icon: <Code />, total: count },
            { value: "commits", label: "Commits", icon: <GitCommit />, total: commits },
          ]}
        />
      </span>
      <span className="flex-1" />
      <StaleBar />
      <button
        type="button"
        onClick={() => setState({ palette: "all" })}
        aria-label="Search files and commands"
        className={`flex h-7 w-52 shrink-0 items-center gap-1.5 rounded-control bg-field pr-1 pl-2 text-body text-ink-3 hover:bg-hover hover:text-ink-2 @max-5xl/title:hidden ${unknown}`}
      >
        <Search width={14} height={14} />
        <span className="flex-1 truncate text-left">Go to…</span>
        <Kbd k="Mod+k" quiet />
      </button>
      <span className={`flex shrink-0 items-center ${unknown}`}>
        {/* The search field's place in a window too narrow for it. */}
        <span className="contents @5xl/title:hidden">
          <IconButton label="Search files and commands" keys="Mod+k" onClick={() => setState({ palette: "all" })}>
            <Search />
          </IconButton>
        </span>
        <IconButton
          label={left ? "Hide the left pane" : "Show the left pane"}
          keys={"Mod+\\"}
          aria-pressed={left}
          onClick={() => layout.showPanel("files")}
        >
          <SidebarCollapse weight={left ? "fill" : "regular"} />
        </IconButton>
        <IconButton
          label={right ? "Hide the right pane" : "Show the right pane"}
          keys="O"
          aria-pressed={right}
          onClick={toggleRightPane}
        >
          <SidebarCollapse weight={right ? "fill" : "regular"} className="-scale-x-100" />
        </IconButton>
        <SettingsButton />
      </span>
      <SubmitReview />
    </header>
  );
}
