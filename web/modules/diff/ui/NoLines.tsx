import type { FileDiffMetadata } from "@pierre/diffs";
import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { hasAdjacentFile, IViewedService } from "~/modules/review/viewed-service";
import { fileSizesQuery } from "~/shared/server/query";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Button, ButtonKey } from "~/ui/Button";
import { EmptyState } from "~/ui/EmptyState";
import { fileSize } from "~/ui/files";
import { ArrowRight, Binary, CursorText, FileMinus, FilePlus, FolderOpen, Page, Terminal } from "~/ui/icons";
import { keyLabel } from "~/ui/keys";
import { fileFacts, type Happened, pathChange } from "../file-facts";

const ICONS: Record<Happened, ReactNode> = {
  added: <FilePlus />,
  deleted: <FileMinus />,
  bytes: <Binary />,
  renamed: <CursorText />,
  moved: <FolderOpen />,
  mode: <Terminal />,
  same: <Page />,
};

/** Each thing that is not as it was: where it is, its size, whether it runs. */
function Facts({ file }: { file: FileDiffMetadata }) {
  const { isBinary, from, runs } = fileFacts(file);
  const path = from ? pathChange(from, file.name) : null;
  return (
    <>
      {path ? (
        <Now name="Path">
          <Path parts={path.from} tone="bg-red-tint text-red-ink" />
          <Path parts={path.to} tone="bg-green-tint text-green-ink" />
        </Now>
      ) : null}
      {isBinary ? <Size file={file} /> : null}
      {/* Alone, the title says it. */}
      {runs && from ? (
        <Now name="Permission">
          <span className="text-ink-3">{runs.before ? "Executable" : "Not executable"}</span>
          <span className="text-ink-2">{runs.after ? "Executable" : "Not executable"}</span>
        </Now>
      ) : null}
    </>
  );
}

/**
 * A change with no lines to draw (a binary, a rename, an empty file, a permission): what happened to
 * the file, why there is nothing to read, and each thing that is not as it was.
 */
export function NoLines({ file }: { file: FileDiffMetadata }) {
  const viewedMarks = useService(IViewedService);
  const isViewed = useStore((s) => s.viewed.has(file.name));
  const hasNext = useStore((s) => hasAdjacentFile(s, 1));
  const { title, about, happened, isBinary, from } = fileFacts(file);
  return (
    <EmptyState
      icon={ICONS[happened]}
      title={title}
      body={about}
      facts={from || isBinary ? <Facts file={file} /> : null}
      actions={
        <>
          {isViewed ? null : (
            <Button tone="secondary" onClick={() => viewedMarks.toggleCurrentFileViewed()}>
              Mark as viewed <ButtonKey>{keyLabel("v")}</ButtonKey>
            </Button>
          )}
          {hasNext ? (
            <Button tone={isViewed ? "secondary" : "ghost"} onClick={() => viewedMarks.openAdjacentFile(1)}>
              Next file <ButtonKey>{keyLabel("j")}</ButtonKey>
            </Button>
          ) : null}
        </>
      }
    />
  );
}

/** One thing that changed: as it was, and as it is. */
function Now({ name, children }: { name: string; children: [before: ReactNode, after: ReactNode] }) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset is for a form's fields
    <div role="group" aria-label={name} className="flex flex-wrap items-center justify-center gap-x-2 text-body">
      {children[0]}
      <ArrowRight width={12} height={12} aria-label="now" className="shrink-0 text-ink-3" />
      {children[1]}
    </div>
  );
}

function Path({ parts: [head, changed, tail], tone }: { parts: string[]; tone: string }) {
  return (
    <span className="min-w-0 font-mono text-caption wrap-anywhere text-ink-2">
      {head}
      {changed ? <span className={`rounded-chip px-0.5 ${tone}`}>{changed}</span> : null}
      {tail}
    </span>
  );
}

/** How large the file is, or was; both, and by how much, when its bytes changed. Its line is there before they are. */
function Size({ file }: { file: FileDiffMetadata }) {
  const rev = useStore((s) => s.rev);
  const { data, error } = useQuery(fileSizesQuery(rev, file.name, file.prevName));
  if (error) return null;
  const [before, after] = [file.type === "new" ? null : data?.old, file.type === "deleted" ? null : data?.new];
  const by = before && after ? after - before : 0;
  return (
    <div className="min-h-5 text-body text-ink-2 tabular-nums">
      {before != null && after != null && by ? (
        <Now name="Size">
          <span className="text-ink-3">{fileSize(before)}</span>
          <span>
            {fileSize(after)}{" "}
            <span className="text-ink-3">
              ({by > 0 ? "+" : "−"}
              {fileSize(Math.abs(by))})
            </span>
          </span>
        </Now>
      ) : before != null || after != null ? (
        fileSize(after ?? before ?? 0)
      ) : null}
    </div>
  );
}
