import { getState, type State, setState } from "./state/state";

/** What the right pane shows, one at a time. */
export type Pane = "outline" | "comments" | "ai" | "people";
/** What the middle of the window shows. */
export type Page = "overview" | "files" | "commits";

type Panes = Pick<State, "reviewOpen" | "agentOpen" | "peopleOpen">;
export const paneOf = (s: Panes): Pane =>
  s.reviewOpen ? "comments" : s.agentOpen ? "ai" : s.peopleOpen ? "people" : "outline";
export const pageOf = (s: Pick<State, "prOpen" | "commitsOpen">): Page =>
  s.prOpen ? "overview" : s.commitsOpen ? "commits" : "files";

/** Whether the right pane is on screen. The outline is a file's, so it is there only beside one. */
export const isRightPaneShown = (s: State) =>
  !s.focusMode &&
  (s.reviewOpen ||
    s.agentOpen ||
    s.peopleOpen ||
    ((s.narrow ? s.overlay === "outline" : s.outlineOpen) &&
      pageOf(s) === "files" &&
      (s.files.length > 0 || s.browse !== null)));

/** Shows one of the right pane's tabs, and the pane with it. */
export function showPane(pane: Pane) {
  setState((s) => ({
    reviewOpen: pane === "comments",
    agentOpen: pane === "ai",
    peopleOpen: pane === "people",
    focusMode: false,
    overlay: s.narrow && pane === "outline" ? "outline" : null,
    ...(pane === "outline" && !s.narrow ? { outlineOpen: true } : {}),
  }));
}

/** Shows the right pane, or puts it away with whatever it shows. */
export function toggleRightPane() {
  if (!isRightPaneShown(getState())) return showPane(pageOf(getState()) === "files" ? "outline" : "comments");
  setState((s) => ({
    reviewOpen: false,
    agentOpen: false,
    peopleOpen: false,
    overlay: null,
    ...(s.narrow ? {} : { outlineOpen: false }),
  }));
}

/** Goes to a page of the review. */
export const showPage = (page: Page) =>
  setState({ prOpen: page === "overview", commitsOpen: page === "commits", focusMode: false, overlay: null });

/** Your comments in the right pane, or the pull request's page. */
export const openSheet = (side: "review" | "pr") => (side === "review" ? showPane("comments") : showPage("overview"));

/**
 * There is a pull request to submit to, or GitHub hasn't said yet whether there is one: the box then
 * opens once it has. A branch opened from its folder has no pull request here until GitHub answers.
 */
export const canSubmit = ({ github, data }: Pick<State, "github" | "data">) =>
  github ? github.status === "ready" : !!data?.web && (!!data.web.pr || data.web.kind === "github");

/** ⌘⇧↵: the box that submits your review; without a pull request to submit to, your comments. */
export function toggleReview() {
  const s = getState();
  if (canSubmit(s)) setState({ submitOpen: !s.submitOpen });
  else if (s.reviewOpen) toggleRightPane();
  else showPane("comments");
}

/**
 * Opens the box that submits your review, for a verdict picked elsewhere (the palette's Approve…).
 * A pull request nit can't read has no review to submit; its page says why.
 */
export const openAtYourReview = () => (canSubmit(getState()) ? setState({ submitOpen: true }) : showPage("overview"));
