import { type RefObject, useMemo, useRef, useState } from "react";
import { INavigationService } from "~/modules/review/navigation-service";
import { counted } from "~/shared/lib/words";
import type { Place } from "~/shared/server/nit";
import { DEFAULT_PEEK_HEIGHT, ILayoutService, MIN_PEEK_HEIGHT } from "~/shared/services/layout-service";
import { useService } from "~/shared/state/service";
import { type Peek, useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { useFocusOnceDrawn } from "~/ui/focus";
import { CodeBracketsSquare, Enlarge, Search, Shrink, Xmark } from "~/ui/icons";
import { Chip, Skeleton } from "~/ui/marks";
import { Resizer } from "~/ui/Resizer";
import { Kbd, Tooltip } from "~/ui/Tooltip";
import { ILookupService, signatureOf } from "../lookup-service";
import { inOrder, type PlaceGroup, PlaceList, PlacePreview } from "./Places";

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

/** The places a lookup found, under their headings; a pick has names instead. */
function groupsOf(peek: Peek | null, showText: boolean): PlaceGroup[] {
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
}

/** A pick's names are side by side, so left and right walk them too. */
const isNext = (e: React.KeyboardEvent, isPick: boolean) =>
  e.key === "ArrowDown" || (e.ctrlKey && e.key === "n") || (isPick && e.key === "ArrowRight");
const isPrevious = (e: React.KeyboardEvent, isPick: boolean) =>
  e.key === "ArrowUp" || (e.ctrlKey && e.key === "p") || (isPick && e.key === "ArrowLeft");

/** Focus once it is drawn, so the keys walk it. */
const useFocusShown = (ref: RefObject<HTMLElement | null>) =>
  useFocusOnceDrawn(ref, (el) => el.scrollIntoView({ block: "nearest" }));

function titleOf(peek: Peek) {
  if (peek.kind === "pick") return TITLES[peek.mode][1];
  return peek.kind === "references" ? TITLES.references[0] : TITLES[peek.what][0];
}

function PeekCard() {
  const lookups = useService(ILookupService);
  const navigation = useService(INavigationService);
  const peek = useStore((s) => s.peek);
  const ref = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const [showText, setShowText] = useState(false);
  const layout = useService(ILayoutService);
  const kept = useStore((s) => s.peekHeight);
  // Enlarged for this look only: the height you dragged to stays the one it opens at.
  const [isLarge, setLarge] = useState(false);
  const groups = useMemo(() => groupsOf(peek, showText), [peek, showText]);
  const places = useMemo(() => inOrder(groups), [groups]);
  useFocusShown(ref);
  if (!peek) return null;

  const isPick = peek.kind === "pick";
  const names = isPick && peek.status === "ready" ? peek.identifiers : [];
  const count = names.length || places.length;
  // A place outside the repository has no page of its own: the preview is all there is of it.
  const open = (loc: Place | undefined) => {
    if (loc && !loc.outside) navigation.openLocation(loc);
  };
  const lookUp = (name: string | undefined) => {
    if (peek.kind === "pick" && name) void lookups.lookUp(peek.mode, { name });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (isNext(e, isPick)) setActive((a) => Math.max(0, Math.min(a + 1, count - 1)));
    else if (isPrevious(e, isPick)) setActive((a) => Math.max(a - 1, 0));
    else if (e.key === "Enter" && e.target !== e.currentTarget) return;
    else if (e.key === "Enter") isPick ? lookUp(names[active]?.name) : open(places[active]);
    else if (e.key === "Escape") lookups.closePeek();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const title = titleOf(peek);
  const selected = places[active];
  const isFound = peek.status === "ready" && !isPick;
  const most = Math.round(window.innerHeight * LARGEST);
  const height = isLarge ? most : Math.min(kept, most);
  return (
    <section
      ref={ref}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: the panel takes focus so arrows and Enter drive it
      tabIndex={0}
      aria-label={title}
      data-peek
      onKeyDown={onKeyDown}
      // Square, with a line above and below, like everything else said under a line: a rounded frame
      // is cut off at the sides here, and only its curled ends show.
      className="@container/peek relative overflow-x-clip border-y border-line bg-surface outline-none focus-visible:border-accent"
    >
      <PeekHeader
        peek={peek}
        title={title}
        selected={selected}
        isLarge={isFound ? isLarge : null}
        onLarge={() => setLarge(!isLarge)}
      />
      {peek.status === "loading" ? <Loading /> : null}
      {peek.status === "error" ? <p className="px-3.5 py-3 text-body text-ink-3">{peek.error}</p> : null}
      {names.length ? <Names names={names.map((n) => n.name)} active={active} onPick={lookUp} /> : null}
      {isFound ? (
        <FoundPlaces
          height={height}
          peek={peek}
          title={title}
          groups={groups}
          places={places}
          selected={selected}
          onSelect={(place) => {
            setActive(places.indexOf(place));
            ref.current?.focus({ preventScroll: true });
          }}
          onOpen={open}
          showText={showText}
          onToggleText={() => setShowText((v) => !v)}
        />
      ) : null}
      <PeekKeys count={count} isPick={isPick} isOutside={!!selected?.outside} />
      {isFound ? (
        <Resizer
          edge="bottom"
          label="Resize"
          value={height}
          min={MIN_PEEK_HEIGHT}
          max={most}
          onChange={(px) => {
            setLarge(false);
            layout.setPeekHeight(px);
          }}
          onReset={() => {
            setLarge(false);
            layout.setPeekHeight(DEFAULT_PEEK_HEIGHT);
          }}
        />
      ) : null}
    </section>
  );
}

/** The most of the window the peek takes, enlarged or dragged. */
const LARGEST = 0.8;

const NAMED = "min-w-0 truncate rounded-chip bg-hover px-1.5 py-px font-mono text-caption text-ink";

/** What was looked up, the signature or name of it, and who answered. */
function PeekHeader({
  peek,
  title,
  selected,
  isLarge,
  onLarge,
}: {
  peek: Peek;
  title: string;
  selected: Place | undefined;
  /** Whether it fills most of the window; null while there is nothing in it to make room for. */
  isLarge: boolean | null;
  onLarge: () => void;
}) {
  const lookups = useService(ILookupService);
  const isReady = peek.status === "ready";
  const name = peek.kind === "pick" ? null : peek.name;
  const signature = peek.kind === "definition" ? (signatureOf(selected?.outside?.hover) ?? peek.signature) : null;
  return (
    <header className="flex h-9 items-center gap-2 pr-1.5 pl-3 shadow-hairline-b">
      <span className="text-ink-3">{peek.kind === "references" ? <Search /> : <CodeBracketsSquare />}</span>
      <span className="shrink-0 text-body font-medium text-ink">{title}</span>
      {signature ? (
        <Tooltip label={signature}>
          <code className={NAMED}>{signature}</code>
        </Tooltip>
      ) : name ? (
        <code className={NAMED}>{name}</code>
      ) : null}
      {isReady && peek.kind === "references" ? (
        <span className="text-caption text-ink-3 tabular-nums">
          {peek.untouched.length + peek.changed.length}
          {peek.truncated ? "+" : ""}
        </span>
      ) : null}
      <span className="ml-auto flex shrink-0 items-center gap-1">
        {isReady && peek.kind === "definition" ? <Answered source={peek.source} /> : null}
        {isLarge === null ? null : (
          <IconButton label={isLarge ? "Back to its size" : "Enlarge"} onClick={onLarge}>
            {isLarge ? <Shrink /> : <Enlarge />}
          </IconButton>
        )}
        <IconButton label="Close" keys="Esc" onClick={() => lookups.closePeek()}>
          <Xmark />
        </IconButton>
      </span>
    </header>
  );
}

/** The names on the line, when it has more than one to look up. */
function Names({ names, active, onPick }: { names: string[]; active: number; onPick: (name: string) => void }) {
  return (
    <div className="flex flex-wrap gap-1.5 p-3">
      {names.map((name, i) => (
        <button
          key={name}
          type="button"
          onClick={() => onPick(name)}
          className={`h-7 rounded-control px-2 font-mono text-body ${
            i === active ? "bg-accent-tint text-ink inset-ring inset-ring-accent" : "bg-hover text-ink-2"
          }`}
        >
          {name}
        </button>
      ))}
    </div>
  );
}

/** The places found, with the code of the one selected beside them; alone, a place is its code. */
function FoundPlaces({
  height,
  peek,
  title,
  groups,
  places,
  selected,
  onSelect,
  onOpen,
  showText,
  onToggleText,
}: {
  /** The list's height, or the most a lone place's code takes. */
  height: number;
  peek: Peek;
  title: string;
  groups: PlaceGroup[];
  places: Place[];
  selected: Place | undefined;
  onSelect: (place: Place) => void;
  onOpen: (place: Place) => void;
  showText: boolean;
  onToggleText: () => void;
}) {
  const name = peek.kind === "pick" ? null : peek.name;
  const text = peek.kind === "references" ? peek.text.length : 0;
  if (!places.length && !text) return <p className="px-3.5 py-3 text-body text-ink-3">{nothing(peek, name)}</p>;
  const isList = places.length > 1 || text > 0;
  return (
    // One height whatever is selected, so the code under the card holds still.
    <div
      className={`flex @max-[560px]/peek:flex-col ${isList ? "" : "[&>section]:flex-auto"}`}
      style={isList ? { height } : { maxHeight: height }}
    >
      {isList ? (
        <div className="w-2/5 max-w-[400px] shrink-0 overflow-y-auto overscroll-y-none pb-1 shadow-hairline-r @max-[560px]/peek:h-1/2 @max-[560px]/peek:w-full @max-[560px]/peek:max-w-none @max-[560px]/peek:shadow-hairline-b">
          <PlaceList label={title} groups={groups} name={name} active={selected} onSelect={onSelect} onOpen={onOpen} />
          {text ? <TextMatches count={text} isShown={showText} onToggle={onToggleText} /> : null}
        </div>
      ) : null}
      {selected ? <PlacePreview loc={selected} onOpen={() => onOpen(selected)} /> : null}
    </div>
  );
}

/** Shows or hides the uses found by name alone. */
const TextMatches = ({ count, isShown, onToggle }: { count: number; isShown: boolean; onToggle: () => void }) => (
  <Tooltip label="In files nit can't parse, so they may be comments">
    <Button tone="ghost" size="sm" className="mx-1.5" onClick={onToggle}>
      {isShown ? "Hide" : "Show"} {counted(count, "text match", "text matches")}
    </Button>
  </Tooltip>
);

/** The keys that work in it as it is. */
function PeekKeys({ count, isPick, isOutside }: { count: number; isPick: boolean; isOutside: boolean }) {
  return (
    <footer className="flex h-8 items-center gap-4 px-3.5 text-caption text-ink-3 shadow-hairline-t">
      {count > 1 ? (
        <span className="flex items-center gap-1.5">
          <Kbd k={isPick ? "ArrowLeft" : "ArrowUp"} quiet />
          <Kbd k={isPick ? "ArrowRight" : "ArrowDown"} quiet /> Move
        </span>
      ) : null}
      {isOutside ? (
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
