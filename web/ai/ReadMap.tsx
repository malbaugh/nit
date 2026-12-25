import { useState } from "react";
import { INavigationService } from "../platform/navigationService";
import { useStore } from "../platform/state";
import { useService } from "../platform/useService";
import { Breakdown } from "../review/files/Breakdown";
import { type ChangedFile, changedFiles } from "../review/files/changeParts";
import { basename } from "../ui/paths";

/**
 * What AI read of the change, part by part: each bar fills as its files are read, so what it
 * never looked at stays dark. `now` is the file it is on. A click opens the file.
 */
export function ReadMap({
  seen,
  now,
  notes,
  children,
}: {
  seen: string[];
  now?: string;
  /** What it said of each file, once it has. */
  notes?: ReadonlyMap<string, string>;
  /** How much was read, said under the bars until you point at a file. */
  children: string;
}) {
  const [at, setAt] = useState<ChangedFile | null>(null);
  const files = useStore((s) => s.files);
  const categories = useStore((s) => s.categories);
  const viewed = useStore((s) => s.viewed);
  const navigation = useService(INavigationService);
  const read = new Set(seen);
  // Comments are the review's own list's to tell.
  const all = changedFiles({ files, categories, viewed, github: null, drafts: [] }, undefined);
  return (
    <div className="px-2 pb-1.5">
      <Breakdown
        files={all}
        telling={{
          fill: (f) => (f.path === now ? "now" : read.has(f.path) ? "seen" : "unseen"),
          isDone: (f) => read.has(f.path),
          done: "Read",
          words: (f) => [read.has(f.path) ? "read by AI" : "not read by AI"],
        }}
        onPoint={setAt}
        onOpen={(f) => void navigation.goToFile(files.findIndex((x) => x.name === f.path))}
      />
      <p className="mt-1 flex h-5 items-center gap-2 text-caption text-ink-3 tabular-nums">
        {at ? (
          <>
            <span className="max-w-3/5 shrink-0 truncate text-ink-2">{basename(at.path)}</span>
            <span className="min-w-0 truncate">{read.has(at.path) ? (notes?.get(at.path) ?? "Read") : "Not read"}</span>
          </>
        ) : (
          children
        )}
      </p>
    </div>
  );
}
