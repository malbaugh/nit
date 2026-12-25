import { Overview } from "../../conversation/PullRequest";
import { type Page, pageOf, paneOf } from "../../conversation/sheets";
import { lastSeen } from "../../platform/lastSeen";
import { useStore } from "../../platform/state";
import { Skeleton, Spinner } from "../../ui/Spinner";
import { statusItem } from "../../ui/statusItem";
import { PaneHeader } from "../../ui/Tabs";
import { PaneShell } from "./PaneShell";
import { FILE_VIEWS, SIDE_VIEWS } from "./panes";
import { TitleBar } from "./TitleBar";

const nothing = () => {};

/**
 * The review's window before the review is in: the same bars and panes in the same places, so what
 * loads fills them and moves nothing. The grey bars stand on the rows that are coming, at their
 * height, and show only if the wait is long enough to see; the step under way is in the status bar.
 */
export function LoadingFrame() {
  const narrow = useStore((s) => s.narrow);
  const left = useStore((s) => s.sidebar);
  const page = useStore(pageOf);
  const pane = useStore(paneOf);
  const isRemembered = useStore((s) => pageOf(s) === "overview" && s.github?.status === "ready");
  const isSearching = useStore((s) => s.searchOpen);
  const rail = useStore((s) => s.widths.outline);
  const right = useStore((s) => s.reviewOpen || s.agentOpen || (s.outlineOpen && pageOf(s) === "files"));
  const step = useStore((s) => s.loading.findLast((l) => !l.done));
  return (
    <div className="flex h-full flex-col" aria-busy="true">
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        {left && !narrow ? (
          <PaneShell side="left">
            <PaneHeader
              label="Which files"
              value={isSearching ? "search" : "changed"}
              options={FILE_VIEWS}
              onChange={nothing}
            />
            <FieldPlace />
            <Rows of={TREE} count={lastSeen ? Math.min(lastSeen.files * 1.4, 40) : 14} />
          </PaneShell>
        ) : null}
        {isRemembered ? (
          <Overview />
        ) : (
          <div className="flex min-w-0 flex-1 flex-col bg-page">
            <div className="flex h-9 shrink-0 items-center pl-3 shadow-hairline-b">
              <Skeleton className="coming w-48" />
            </div>
            <Middle page={page} />
          </div>
        )}
        {page === "overview" && !isRemembered && !right && !narrow ? (
          <div className="max-w-[36vw] shrink-0 bg-canvas shadow-hairline-l" style={{ width: rail }}>
            <div className="h-9 shadow-hairline-b" />
          </div>
        ) : null}
        {right && !narrow ? (
          <PaneShell side="right">
            <PaneHeader
              label="What is beside the code"
              value={pane}
              options={page === "files" ? SIDE_VIEWS : SIDE_VIEWS.slice(1)}
              onChange={nothing}
            />
            {pane === "outline" ? <FieldPlace /> : <div className="h-2" />}
            <Rows of={SYMBOLS} count={9} />
          </PaneShell>
        ) : null}
      </div>
      <footer className="relative z-20 flex h-6 shrink-0 items-center bg-canvas px-1 whitespace-nowrap shadow-hairline-t">
        {step ? (
          <output className={`coming ${statusItem("text-ink-3 hover:bg-transparent")}`}>
            <Spinner />
            {step.label}
          </output>
        ) : null}
      </footer>
    </div>
  );
}

/** Where the filter box comes: the box itself, so only its text arrives. */
const FieldPlace = () => (
  <div className="shrink-0 px-2 pt-2 pb-1.5">
    <div className="h-7 rounded-control bg-field" />
  </div>
);

/** How far in a row starts and how long its name is, in pixels: a tree's shape, and an outline's. */
const TREE: [indent: number, width: number][] = [
  [0, 44],
  [22, 96],
  [44, 72],
  [44, 88],
  [22, 64],
  [44, 104],
  [44, 60],
  [44, 92],
  [44, 76],
];
const SYMBOLS: [indent: number, width: number][] = [
  [0, 104],
  [0, 72],
  [0, 88],
  [0, 128],
  [0, 56],
];

function Rows({ of, count }: { of: [indent: number, width: number][]; count: number }) {
  return (
    <div aria-hidden className="coming min-h-0 flex-1 overflow-hidden px-3">
      {Array.from({ length: Math.ceil(count) }, (_, i) => {
        const [indent, width] = of[i % of.length];
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: bars that never move
          <div key={i} className="flex h-7 items-center gap-2" style={{ paddingLeft: indent }}>
            <Skeleton className="size-3.5 rounded-chip" />
            <span style={{ width }}>
              <Skeleton />
            </span>
          </div>
        );
      })}
    </div>
  );
}

/** Lines of code, 20px each as the diff draws them, or the head and text of a page. */
const CODE = [
  38, 52, 46, 0, 24, 58, 64, 41, 30, 0, 22, 47, 69, 54, 36, 18, 0, 33, 61, 49, 27, 55, 44, 0, 20, 63, 51, 35,
];
function Middle({ page }: { page: Page }) {
  if (page !== "files")
    return (
      <div aria-hidden className="coming space-y-3 px-3 pt-6">
        <Skeleton className="h-3 w-80" />
        <Skeleton className="w-56" />
        <Skeleton className="mt-8 w-[60%]" />
        <Skeleton className="w-[48%]" />
      </div>
    );
  return (
    <div aria-hidden className="coming min-h-0 flex-1 overflow-hidden pt-2.5 pl-14">
      {CODE.map((width, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: bars that never move
        <div key={i} className="flex h-5 items-center">
          <span style={{ width: `${width}%` }}>{width ? <Skeleton /> : null}</span>
        </div>
      ))}
    </div>
  );
}
