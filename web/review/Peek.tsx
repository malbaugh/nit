import { useEffect, useMemo, useRef, useState } from "react";
import { retryEachFrame } from "../base/async";
import { ILookupService, signatureOf } from "../platform/lookupService";
import { INavigationService } from "../platform/navigationService";
import { type Peek, useStore } from "../platform/state";
import type { Location } from "../platform/types";
import { useService } from "../platform/useService";
import { Button } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { IconButton } from "../ui/IconButton";
import { CodeBracketsSquare, Search, Xmark } from "../ui/icons";
import { Kbd } from "../ui/Kbd";
import { Skeleton } from "../ui/Spinner";
import { Tooltip } from "../ui/Tooltip";
import { inOrder, type PlaceGroup, PlaceList, PlacePreview } from "./Places";

/** Pierre mounts what it draws a frame or two late: focusing it is tried this many frames. */
const FOCUS_TRIES = 20;

const TITLES = {
  definition: ["Definition", "Go to definition of…"],
  type: ["Type definition", "Go to the type of…"],
  implementations: ["Implementations", "Find implementations of…"],
  callers: ["Callers", "Find callers of…"],
  references: ["References", "Find references to…"],
} as const;

/** Who answered, as an indicator: the language server, or nit's reading of the syntax. */
function Answered({ source }: { source: "lsp" | "tree-sitter" | null }) {
  if (!source) return null;
  return (
    <Tooltip label={source === "lsp" ? "From the language server" : "From nit's reading of the syntax"}>
      <Chip>{source === "lsp" ? "LSP" : "Syntax"}</Chip>
    </Tooltip>
  );
}

export function PeekAnnotation() {
  const peek = useStore((s) => s.peek);
  if (!peek) return null;
  // Each lookup that lands starts afresh: on its first row, without text matches or more opened.
  return <PeekCard key={`${peek.kind}:${peek.status}:${peek.at.line}`} />;
}

function PeekCard() {
  const lookups = useService(ILookupService);
  const navigation = useService(INavigationService);
  const peek = useStore((s) => s.peek);
  const ref = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const [showText, setShowText] = useState(false);
  const names = peek?.kind === "pick" && peek.status === "ready" ? peek.identifiers : [];
  const groups = useMemo((): PlaceGroup[] => {
    if (!peek || peek.status !== "ready" || peek.kind === "pick") return [];
    if (peek.kind === "definition") return [{ title: "", places: peek.results }];
    return [
      {
        title: "Unchanged uses",
        hint: "Lines this review didn't touch. Check they still work.",
        places: peek.untouched,
      },
      { title: "Changed uses", places: peek.changed },
      ...(showText
        ? [{ title: "Text matches", hint: "In files nit can't parse, so they may be comments.", places: peek.text }]
        : []),
    ];
  }, [peek, showText]);
  const places = useMemo(() => inOrder(groups), [groups]);
  const count = names.length || places.length;

  // Focus once it is drawn, so the keys walk it.
  useEffect(() => {
    let tries = 0;
    const focusing = retryEachFrame(() => {
      ref.current?.focus({ preventScroll: true });
      const isDone = document.activeElement === ref.current || tries++ >= FOCUS_TRIES;
      if (isDone) ref.current?.scrollIntoView({ block: "nearest" });
      return isDone;
    }, FOCUS_TRIES);
    return () => focusing.dispose();
  }, []);

  if (!peek) return null;

  const isPick = peek.kind === "pick";
  // A place outside the repository has no page of its own: the preview is all there is of it.
  const open = (loc: Location | undefined) => {
    if (loc && !loc.outside) navigation.openLocation(loc);
  };
  const lookUp = (name: string | undefined) => {
    if (peek.kind === "pick" && name) void lookups.lookUp(peek.mode, { name });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" || (e.ctrlKey && e.key === "n") || (isPick && e.key === "ArrowRight"))
      setActive((a) => Math.max(0, Math.min(a + 1, count - 1)));
    else if (e.key === "ArrowUp" || (e.ctrlKey && e.key === "p") || (isPick && e.key === "ArrowLeft"))
      setActive((a) => Math.max(a - 1, 0));
    else if (e.key === "Enter" && e.target !== e.currentTarget) return;
    else if (e.key === "Enter") isPick ? lookUp(names[active]?.name) : open(places[active]);
    else if (e.key === "Escape") lookups.closePeek();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const title =
    peek.kind === "pick"
      ? TITLES[peek.mode][1]
      : peek.kind === "references"
        ? TITLES.references[0]
        : TITLES[peek.what][0];
  const name = peek.kind === "pick" ? null : peek.name;
  const icon = peek.kind === "references" ? <Search /> : <CodeBracketsSquare />;
  const selected = places[active];
  const signature = peek.kind === "definition" ? (signatureOf(selected?.outside?.hover) ?? peek.signature) : null;
  const text = peek.kind === "references" && peek.status === "ready" ? peek.text.length : 0;

  return (
    <section
      ref={ref}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: the panel takes focus so arrows and Enter drive it
      tabIndex={0}
      aria-label={title}
      data-peek
      onKeyDown={onKeyDown}
      className="@container/peek max-w-[1120px] overflow-hidden rounded-card bg-surface shadow-raised outline-none focus-visible:shadow-focus-card"
    >
      <header className="flex h-9 items-center gap-2 pr-1.5 pl-3 shadow-hairline-b">
        <span className="text-ink-3">{icon}</span>
        <span className="shrink-0 text-body font-medium text-ink">{title}</span>
        {signature ? (
          <Tooltip label={signature}>
            <code className="min-w-0 truncate rounded-chip bg-hover px-1.5 py-px font-mono text-caption text-ink">
              {signature}
            </code>
          </Tooltip>
        ) : name ? (
          <code className="min-w-0 truncate rounded-chip bg-hover px-1.5 py-px font-mono text-caption text-ink">
            {name}
          </code>
        ) : null}
        {peek.status === "ready" && peek.kind === "references" ? (
          <span className="text-caption text-ink-3 tabular-nums">
            {peek.untouched.length + peek.changed.length}
            {peek.truncated ? "+" : ""}
          </span>
        ) : null}
        <span className="ml-auto flex shrink-0 items-center gap-1">
          {peek.kind === "definition" && peek.status === "ready" ? <Answered source={peek.source} /> : null}
          <IconButton label="Close" keys="Esc" onClick={() => lookups.closePeek()}>
            <Xmark />
          </IconButton>
        </span>
      </header>

      {peek.status === "loading" ? <Loading /> : null}
      {peek.status === "error" ? <p className="px-3.5 py-3 text-body text-ink-3">{peek.error}</p> : null}

      {names.length ? (
        <div className="flex flex-wrap gap-1.5 p-3">
          {names.map((it, i) => (
            <button
              key={it.name}
              type="button"
              onClick={() => lookUp(it.name)}
              className={`h-7 rounded-control px-2 font-mono text-body ${
                i === active ? "bg-accent-tint text-ink inset-ring inset-ring-accent" : "bg-hover text-ink-2"
              }`}
            >
              {it.name}
            </button>
          ))}
        </div>
      ) : null}

      {peek.status === "ready" && !isPick ? (
        places.length || text ? (
          // One height whatever is selected, so the code under the card holds still.
          <div
            className={`flex @max-[560px]/peek:flex-col ${places.length > 1 || text ? "h-80" : "max-h-80 [&>section]:flex-auto"}`}
          >
            {places.length > 1 || text ? (
              <div className="w-2/5 max-w-[400px] shrink-0 overflow-y-auto overscroll-y-none pb-1 shadow-hairline-r @max-[560px]/peek:h-1/2 @max-[560px]/peek:w-full @max-[560px]/peek:max-w-none @max-[560px]/peek:shadow-hairline-b">
                <PlaceList
                  label={title}
                  groups={groups}
                  name={name}
                  active={selected}
                  onSelect={(l) => {
                    setActive(places.indexOf(l));
                    ref.current?.focus({ preventScroll: true });
                  }}
                  onOpen={open}
                />
                {text ? (
                  <Tooltip label="In files nit can't parse, so they may be comments">
                    <Button tone="ghost" size="sm" className="mx-1.5" onClick={() => setShowText((v) => !v)}>
                      {showText ? "Hide" : "Show"} {text} text {text === 1 ? "match" : "matches"}
                    </Button>
                  </Tooltip>
                ) : null}
              </div>
            ) : null}
            {selected ? <PlacePreview loc={selected} onOpen={() => open(selected)} /> : null}
          </div>
        ) : (
          <p className="px-3.5 py-3 text-body text-ink-3">{nothing(peek, name)}</p>
        )
      ) : null}

      <footer className="flex h-8 items-center gap-4 px-3.5 text-caption text-ink-3 shadow-hairline-t">
        {count > 1 ? (
          <span className="flex items-center gap-1.5">
            <Kbd k={isPick ? "ArrowLeft" : "ArrowUp"} quiet />
            <Kbd k={isPick ? "ArrowRight" : "ArrowDown"} quiet /> Move
          </span>
        ) : null}
        {selected?.outside ? (
          <span>Outside this repository, read-only</span>
        ) : count ? (
          <span className="flex items-center gap-1.5">
            <Kbd k="Enter" quiet /> {isPick ? "Look up" : "Open"}
          </span>
        ) : null}
        <span className="flex items-center gap-1.5">
          <Kbd k="Esc" quiet /> Close
        </span>
      </footer>
    </section>
  );
}

/** Why there is nothing to show, and what would change that. */
function nothing(peek: Peek, name: string | null) {
  if (peek.kind === "references") return `No uses of ${name} found in code.`;
  if (peek.kind === "pick") return null;
  if (peek.note) return peek.note;
  if (peek.what === "definition")
    return `No definition${name ? ` of ${name}` : ""} in this repository. It may come from a dependency.`;
  if (peek.source === null) return "This needs a language server: turn one on for this repository in the Outline.";
  return `None found${name ? ` for ${name}` : ""}.`;
}

/** Appears only if the lookup takes longer than 150ms, so fast results don't flash. */
function Loading() {
  return (
    <div className="space-y-2 px-2.5 py-2.5 coming">
      {[70, 48, 60].map((w) => (
        <div key={w} style={{ width: `${w}%` }}>
          <Skeleton />
        </div>
      ))}
    </div>
  );
}
