import { useDebouncedValue } from "@tanstack/react-pacer/debouncer";
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { GroupedVirtuoso, type GroupedVirtuosoHandle } from "react-virtuoso";
import { api } from "../platform/api";
import { INavigationService } from "../platform/navigationService";
import { FIXED } from "../platform/query";
import { type State, setState, useStore } from "../platform/state";
import { useService } from "../platform/useService";
import { Field } from "../ui/Field";
import { FileRow } from "../ui/FileRow";
import { Search } from "../ui/icons";
import { MatchedLine } from "../ui/MatchedLine";
import { Tooltip } from "../ui/Tooltip";
import { search as handles } from "./handles";
import { type Found, type FoundFile, foundFiles } from "./results";

type Results = { files: FoundFile[]; next: string | null; regexError?: string; error?: string };

// Coming back to the screen (Back from a result) shows the same results (kept by Query) at the
// same match: the match is kept here, with the search it belongs to.
const memo = { key: "", active: 0 };

const keyOf = (s: State["search"]) => `${s.regex ? 1 : 0}${s.caseSensitive ? 1 : 0}${s.query}`;

function Toggle({
  on,
  label,
  keys,
  onClick,
  children,
}: {
  on: boolean;
  label: string;
  keys: string;
  onClick: () => void;
  children: string;
}) {
  return (
    <Tooltip label={label} keys={keys}>
      <button
        type="button"
        aria-pressed={on}
        aria-label={label}
        onClick={onClick}
        className={`h-5 min-w-5 rounded-chip px-1 font-mono text-micro ${
          on ? "bg-accent-tint text-accent-ink" : "text-ink-3 hover:bg-hover hover:text-ink"
        }`}
      >
        {children}
      </button>
    </Tooltip>
  );
}

/** The diff's own edge on a line this review added or removed. */
function ChangeEdge({ change }: { change: NonNullable<Found["change"]> }) {
  return (
    <span
      role="img"
      aria-label={change === "added" ? "Added" : "Removed"}
      title={change === "added" ? "Added in this review" : "Removed in this review"}
      className={`absolute inset-y-0.5 left-0 w-0.5 rounded-full ${change === "added" ? "bg-green" : "bg-red"}`}
    />
  );
}

/**
 * Search across the whole repository, beside the code: a row for each match, under its file. A row
 * opens in the middle and the list stays, so you read one match after another. ↑↓ move between
 * them, Enter opens one, Esc gives the keyboard back to the code.
 */
export function SearchList() {
  const navigation = useService(INavigationService);
  const search = useStore((s) => s.search);
  const files = useStore((s) => s.files);
  const rev = useStore((s) => s.rev);
  // Live as you type, after a short pause; the toggles wait with it.
  const [term] = useDebouncedValue(search, { wait: 120 });
  const key = keyOf(term);
  const [active, setActive] = useState(memo.key === key ? memo.active : 0);
  const list = useRef<GroupedVirtuosoHandle>(null);
  const input = useRef<HTMLInputElement>(null);
  const set = (patch: Partial<State["search"]>) => setState((s) => ({ search: { ...s.search, ...patch } }));
  useEffect(() => {
    handles.focus = () => {
      input.current?.focus();
      input.current?.select();
    };
    return () => {
      handles.focus = null;
    };
  }, []);

  // Page by page as the list nears its end. A newer search wins over a slower older one, and the
  // older results stay on screen until it answers.
  const typed = !!search.query.trim();
  const q = useInfiniteQuery({
    queryKey: ["search", rev, term.query, term.regex, term.caseSensitive],
    // The folder is searched as it is on disk, and what the change removed is only on the base: asked
    // for with the first page, so the list comes in whole.
    queryFn: async ({ pageParam }) => {
      const [found, removed] = await Promise.all([
        api.search(term.query, term.regex, term.caseSensitive, pageParam),
        pageParam ? undefined : api.searchRemoved(term.query, term.regex, term.caseSensitive).catch(() => []),
      ]);
      return { ...found, removed };
    },
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next ?? undefined,
    enabled: !!term.query.trim(),
    placeholderData: keepPreviousData,
    retry: false,
    ...FIXED,
  });
  const pages = typed ? q.data?.pages : undefined;
  const results = useMemo((): Results | null => {
    // Say so: an empty list would read as "nothing typed yet".
    if (typed && q.error) return { files: [], next: null, error: q.error.message };
    if (!pages) return null;
    return {
      files: foundFiles(pages, files),
      next: pages.at(-1)?.next ?? null,
      regexError: pages[0]?.regexError,
    };
  }, [typed, q.error, pages, files]);
  const loading = typed && (term !== search || q.isFetching);

  // A new search's first answer starts at its first match.
  const answered = typed && !q.isPlaceholderData && !!q.data;
  useEffect(() => {
    if (!answered || memo.key === key) return;
    memo.key = key;
    setActive(0);
    list.current?.scrollToIndex({ index: 0 });
  }, [answered, key]);
  useEffect(() => {
    memo.active = active;
  }, [active]);

  const more = () => {
    if (q.hasNextPage && !q.isFetchingNextPage) void q.fetchNextPage();
  };

  const groups = results?.files ?? [];
  const flat = useMemo(() => (results?.files ?? []).flatMap((g) => g.list), [results]);
  const current = flat[active];

  const openAt = ({ path, line, change }: Found) => {
    if (change === "removed")
      void navigation.goToLine(
        files.findIndex((f) => f.name === path),
        "deletions",
        line,
      );
    else navigation.openLocation({ path, line });
    setState({ marking: true });
  };
  const pick = (index: number) => {
    setActive(index);
    openAt(flat[index]);
  };
  // Enter before the answer is in opens its first match once it is, not one of the search before.
  const isAnswered = !loading || (answered && term === search);
  const opensFirst = useRef<string | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: once the answer to that Enter is in
  useEffect(() => {
    const asked = opensFirst.current;
    if (asked === null || !isAnswered) return;
    opensFirst.current = null;
    if (asked === keyOf(search) && flat[0]) pick(0);
  }, [isAnswered]);
  const at = useRef(active);
  useLayoutEffect(() => {
    at.current = active;
  }, [active]);
  const move = (d: number) => {
    if (!flat.length) return;
    const next = Math.min(flat.length - 1, Math.max(0, at.current + d));
    at.current = next; // key repeat can outrun renders
    setActive(next);
    list.current?.scrollIntoView({ index: next, behavior: "auto" });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === "ArrowDown" || (e.ctrlKey && e.key === "n")) move(1);
    else if (e.key === "ArrowUp" || (e.ctrlKey && e.key === "p")) move(-1);
    else if (e.key === "PageDown") move(10);
    else if (e.key === "PageUp") move(-10);
    else if (e.key === "Enter" && (e.target as Element).closest("button, a")) return;
    else if (e.key === "Enter" && !isAnswered) opensFirst.current = keyOf(search);
    else if (e.key === "Enter" && current) openAt(current);
    else if (e.key === "Escape") (document.activeElement as HTMLElement | null)?.blur();
    else if (mod && e.altKey && e.code === "KeyR") set({ regex: !search.regex });
    else if (mod && e.altKey && e.code === "KeyC") set({ caseSensitive: !search.caseSensitive });
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const many = (n: number, one: string, more: string) =>
    `${n.toLocaleString("en")}${results?.next ? "+" : ""} ${n === 1 ? one : more}`;
  const summary =
    !typed || !results || results.error
      ? null
      : flat.length
        ? `${many(flat.length, "result", "results")} in ${many(groups.length, "file", "files")}`
        : null;

  return (
    <section
      aria-label="Search the repository"
      tabIndex={-1}
      onKeyDown={onKeyDown}
      className="flex min-h-0 flex-1 flex-col outline-none"
    >
      <div className="shrink-0 px-2 pt-2">
        <Field
          ref={input}
          autoFocus
          icon={<Search />}
          value={search.query}
          onChange={(e) => set({ query: e.target.value })}
          onFocus={(e) => e.currentTarget.select()}
          placeholder="Search the repository"
          aria-label="Search text"
          spellCheck={false}
          className="pr-1!"
          trailing={
            <span className="flex shrink-0 items-center gap-0.5">
              <Toggle
                on={search.caseSensitive}
                label="Match case"
                keys="Mod+Alt+c"
                onClick={() => set({ caseSensitive: !search.caseSensitive })}
              >
                Aa
              </Toggle>
              <Toggle
                on={search.regex}
                label="Regular expression"
                keys="Mod+Alt+r"
                onClick={() => set({ regex: !search.regex })}
              >
                .*
              </Toggle>
            </span>
          }
        />
      </div>
      <p className="flex h-7 shrink-0 items-center px-3 text-caption text-ink-3 tabular-nums" aria-live="polite">
        {summary ??
          (results?.error
            ? `Search failed: ${results.error}`
            : typed && results && !loading
              ? `No results${search.caseSensitive ? " with this case" : ""}`
              : typed
                ? "Searching…"
                : "Files as they are on disk")}
      </p>
      {results?.regexError ? (
        <p className="shrink-0 px-3 pb-1.5 text-caption text-orange-ink">
          Not a valid regular expression: searched as plain text.
        </p>
      ) : null}
      {flat.length ? (
        <GroupedVirtuoso
          ref={list}
          tabIndex={-1}
          className="min-h-0 flex-1 scrolls"
          groupCounts={groups.map((g) => g.list.length)}
          endReached={more}
          increaseViewportBy={400}
          groupContent={(gi) => {
            const g = groups[gi];
            return (
              <div className="bg-canvas">
                <FileRow path={g.path} count={g.list.length} isChanged={g.isChanged} />
              </div>
            );
          }}
          itemContent={(i) => {
            const m = flat[i];
            return (
              <div className="px-1.5">
                <button
                  type="button"
                  aria-current={i === active || undefined}
                  onClick={() => pick(i)}
                  className="relative flex h-6 w-full items-center gap-2 rounded-chip px-2 text-left text-ink-2 hover:bg-hover aria-current:bg-selected aria-current:text-ink"
                >
                  {m.change ? <ChangeEdge change={m.change} /> : null}
                  <MatchedLine text={m.text} ranges={m.ranges} />
                  <span className="shrink-0 font-mono text-micro text-ink-3 tabular-nums">{m.line}</span>
                </button>
              </div>
            );
          }}
        />
      ) : null}
    </section>
  );
}
