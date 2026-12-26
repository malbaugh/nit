import { parseDiffFromFile } from "@pierre/diffs";
import { type CSSProperties, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useCodeMetrics } from "~/modules/diff/code-view";
import { PlainDiff } from "~/modules/diff/ui/pool";
import { CodeBlock, langFor } from "~/modules/highlight/ui/CodeBlock";
import { counted } from "~/shared/lib/words";
import type { ConflictFile } from "~/shared/server/nit";
import type { ConflictSide } from "~/shared/server/repo";
import { type ConflictPick, setState, useStore } from "~/shared/state/state";
import { Button } from "~/ui/Button";
import { Check, MagicWand, NavArrowDown } from "~/ui/icons";
import { Kbd, Tooltip } from "~/ui/Tooltip";
import { edit, take } from "../session";
import { HOW, mergedParts, nameOf, type Operation, type Region, RULE } from "../sides";
import { LaneHead } from "./LaneHead";

const trimmed = (text: string) => text.replace(/\n$/, "");

/** Lines both sides have: this many stay beside a conflict, and more than this many fold between. */
const BESIDE = 12;
const FOLD_OVER = 40;
/** Lines a fold gives back at a press, so a very long file is never drawn whole at once. */
const MORE = 400;

/** The diff's own text size, line height and line-number column, for code drawn beside it. */
export function useCodeStyle(lines: number) {
  const fontSize = useStore((s) => s.prefs.fontSize);
  const { lineHeight } = useCodeMetrics();
  return {
    fontSize,
    lineHeight: `${lineHeight}px`,
    "--digits": `${Math.max(3, String(lines).length)}ch`,
  } as CSSProperties;
}

/**
 * The file as it will be, top to bottom, forking where the two sides conflict: a lane for each,
 * and one line again once a side is taken. The conflict you are on shows what each side did to
 * the base, and its result to type in; the others show their lines, and a click goes to one.
 */
export function MergedFile({
  file,
  picks,
  index,
  op,
  narrow,
  onResolve,
}: {
  file: ConflictFile;
  picks: readonly (ConflictPick | null)[];
  index: number;
  op: Operation;
  narrow: boolean;
  onResolve: () => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const chunks = file.chunks ?? [];
  const { parts, lines } = mergedParts(chunks, picks);
  const style = useCodeStyle(lines);

  // The conflict you go to comes into view; one you can see stays where it is.
  useLayoutEffect(() => {
    const box = scroller.current;
    const el = box?.querySelector<HTMLElement>(`[data-conflict="${index}"]`);
    if (!box || !el) return;
    const top = el.getBoundingClientRect().top - box.getBoundingClientRect().top;
    if (top < 0 || top > box.clientHeight * 0.5) box.scrollTop += top - box.clientHeight * 0.2;
  }, [index]);

  return (
    <div
      ref={scroller}
      className="merged min-h-0 flex-1 overflow-auto overscroll-none pt-2 pb-[30vh] font-mono"
      style={style}
    >
      {parts.map((part) =>
        part.region ? (
          part.at === index ? (
            <Current
              key={part.id}
              {...part}
              file={file}
              pick={picks[part.at] ?? null}
              op={op}
              narrow={narrow}
              onResolve={onResolve}
            />
          ) : (
            <Other key={part.id} {...part} path={file.path} pick={picks[part.at] ?? null} op={op} narrow={narrow} />
          )
        ) : (
          <Same key={part.id} {...part} path={file.path} />
        ),
      )}
    </div>
  );
}

/** Lines both sides have. A long stretch folds, but for what is beside a conflict. */
function Same({
  text,
  start,
  path,
  isFirst,
  isLast,
}: {
  text: string;
  start: number;
  path: string;
  isFirst: boolean;
  isLast: boolean;
}) {
  const [shown, setShown] = useState(0);
  if (!text) return null;
  const lines = trimmed(text).split("\n");
  const lang = langFor(path);
  const head = (isFirst ? 0 : BESIDE) + shown;
  const tail = isLast ? 0 : BESIDE;
  const folded = lines.length - head - tail;
  if (lines.length <= FOLD_OVER || folded <= 0)
    return <CodeBlock source={lines.join("\n")} lang={lang} startLine={start} />;
  return (
    <>
      {head ? <CodeBlock source={lines.slice(0, head).join("\n")} lang={lang} startLine={start} /> : null}
      <button
        type="button"
        onClick={() => setShown((s) => s + MORE)}
        className="flex h-7 w-full items-center gap-2 bg-canvas px-3 text-left font-sans text-caption text-ink-3 hover:text-ink"
      >
        <NavArrowDown width={12} height={12} />
        {counted(folded, "unchanged line")}
      </button>
      {tail ? (
        <CodeBlock source={lines.slice(-tail).join("\n")} lang={lang} startLine={start + lines.length - tail} />
      ) : null}
    </>
  );
}

const goTo = (at: number) => setState((s) => ({ conflict: { ...s.conflict, at } }));

/** A conflict you aren't on: its result once it has one, else each side's lines in its lane. */
function Other({
  region,
  at,
  start,
  path,
  pick,
  op,
  narrow,
}: {
  region: Region;
  at: number;
  start: number;
  path: string;
  pick: ConflictPick | null;
  op: Operation;
  narrow: boolean;
}) {
  const lang = langFor(path);
  const go = (
    <button
      type="button"
      aria-label={`Go to conflict ${at + 1}`}
      onClick={() => goTo(at)}
      className="absolute inset-0 z-1 rounded-chip outline-none hover:bg-hover focus-visible:shadow-focus-field"
    />
  );
  if (pick)
    return (
      <section data-conflict={at} data-settled={pick.how} aria-label={`Conflict ${at + 1}`} className="relative">
        {pick.text ? (
          <CodeBlock source={trimmed(pick.text)} lang={lang} startLine={start} />
        ) : (
          <p className="code-aside text-ink-3">Both sides' lines are removed</p>
        )}
        <span className="absolute top-0 right-3 flex h-5 items-center gap-1 bg-page pl-2 font-sans text-caption text-ink-3">
          <Check width={12} height={12} weight="bold" className="text-green" />
          {HOW[pick.how](op, pick)}
        </span>
        {go}
      </section>
    );
  const lanes = [
    { side: "ours" as const, text: region.ours, line: region.lines[1] },
    { side: "theirs" as const, text: region.theirs, line: region.lines[2] },
  ];
  return (
    <section data-conflict={at} aria-label={`Conflict ${at + 1}`} className="relative my-1 shadow-hairline-y">
      <div className={`grid opacity-65 ${narrow ? "" : "grid-cols-2"}`}>
        {lanes.map((l) => (
          <div key={l.side} data-lane={l.side} className="min-w-0 overflow-hidden">
            <p className="flex h-6 items-center pl-3 font-sans text-caption text-ink-3">{nameOf(op[l.side])}</p>
            {l.text ? (
              <CodeBlock source={trimmed(l.text)} lang={lang} startLine={l.line} />
            ) : (
              <p className="code-aside text-ink-3">Removes these lines</p>
            )}
          </div>
        ))}
      </div>
      {go}
    </section>
  );
}

/** The conflict you are on: each side as its change to the base, then the result, to take or type. */
function Current({
  region,
  at,
  start,
  file,
  pick,
  op,
  narrow,
  onResolve,
}: {
  region: Region;
  at: number;
  start: number;
  file: ConflictFile;
  pick: ConflictPick | null;
  op: Operation;
  narrow: boolean;
  onResolve: () => void;
}) {
  const side = (of: "ours" | "theirs") => (
    <Side
      side={of}
      op={op}
      last={file.last[of === "ours" ? 0 : 1]}
      path={file.path}
      id={`${file.seen}:${at}`}
      base={region.base}
      text={region[of]}
      baseLine={region.lines[0]}
      line={region.lines[of === "ours" ? 1 : 2]}
      taken={pick?.how === of}
      passed={pick?.how === (of === "ours" ? "theirs" : "ours")}
    />
  );
  return (
    <section data-conflict={at} aria-current className="mt-1 shadow-hairline-t" aria-label={`Conflict ${at + 1}`}>
      <div className={`grid ${narrow ? "" : "grid-cols-2"}`}>
        {side("ours")}
        {side("theirs")}
      </div>
      <div className="flex h-7 items-center gap-2 pr-2 pl-3 font-sans text-body">
        <span className="font-medium text-ink">Result</span>
        {pick ? (
          <Tooltip label={pick.how === "rule" ? `Rule: ${RULE[pick.rule ?? ""] ?? pick.rule}` : "How it was resolved"}>
            <span className="flex h-5 items-center gap-1 rounded-chip bg-field px-1.5 text-caption text-ink-2">
              {pick.how === "rule" ? <MagicWand width={12} height={12} /> : null}
              {HOW[pick.how](op, pick)}
            </span>
          </Tooltip>
        ) : null}
        <span className="ml-auto flex items-center gap-1">
          <Tooltip label={`Keep both: ${nameOf(op.ours)}'s lines, then ${nameOf(op.theirs)}'s`}>
            <Button tone="ghost" size="sm" onClick={() => take("ours-theirs")}>
              Both <Kbd action="conflict-both" quiet />
            </Button>
          </Tooltip>
          <Tooltip label={`Keep both: ${nameOf(op.theirs)}'s lines, then ${nameOf(op.ours)}'s`}>
            <Button tone="ghost" size="sm" onClick={() => take("theirs-ours")}>
              {nameOf(op.theirs)} first <Kbd action="conflict-both-reversed" quiet />
            </Button>
          </Tooltip>
        </span>
      </div>
      {/* The box to type in lies over the highlighted lines and shows itself when it has focus. */}
      <div data-result={pick?.how ?? "open"} className="group relative mb-2">
        <div className="group-focus-within:invisible">
          {pick?.text ? (
            <CodeBlock source={trimmed(pick.text)} lang={langFor(file.path)} startLine={start} />
          ) : (
            <p className="code-aside text-ink-3">
              {pick ? "Both sides' lines are removed" : "Take a side, or press e and type the result"}
            </p>
          )}
        </div>
        <textarea
          data-conflict-result
          aria-label="Result"
          spellCheck={false}
          value={pick?.text ?? ""}
          onChange={(e) => edit(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") e.currentTarget.blur();
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) onResolve();
            e.stopPropagation();
          }}
          className="code-typed absolute inset-0 size-full resize-none overflow-hidden bg-transparent whitespace-pre text-ink opacity-0 outline-none focus:opacity-100"
        />
      </div>
    </section>
  );
}

/** One side of a conflict: what it did to the base's lines, and who last changed the file there. */
function Side(props: {
  side: "ours" | "theirs";
  op: Operation;
  last: ConflictSide | null;
  path: string;
  id: string;
  base: string;
  text: string;
  /** Where the region starts in the base, and on this side. */
  baseLine: number;
  line: number;
  taken: boolean;
  /** The other side was taken: this one steps back. */
  passed: boolean;
}) {
  const { side, op, last, path, id, base, text, baseLine, line, taken, passed } = props;
  const diff = useMemo(() => {
    if (base === text) return null;
    const parsed = parseDiffFromFile(
      { name: path, contents: base, cacheKey: `conflict:${id}:base` },
      { name: path, contents: text, cacheKey: `conflict:${id}:${side}` },
    );
    // Parsed as a file of its own, numbered from 1: moved to where the lines are in each version.
    const hunks = parsed.hunks.map((h) => ({
      ...h,
      deletionStart: h.deletionStart + baseLine - 1,
      additionStart: h.additionStart + line - 1,
    }));
    return { ...parsed, hunks };
  }, [base, text, path, id, side, baseLine, line]);
  return (
    <section data-lane={side} data-passed={passed || undefined} className="min-w-0">
      <LaneHead side={side} op={op} last={last}>
        <Button tone="ghost" size="sm" className={taken ? "text-green!" : ""} onClick={() => take(side)}>
          {taken ? <Check width={14} height={14} weight="bold" /> : null}
          {taken ? "Taken" : "Take"} <Kbd action={side === "ours" ? "conflict-ours" : "conflict-theirs"} quiet />
        </Button>
      </LaneHead>
      {diff ? (
        <PlainDiff diff={diff} />
      ) : (
        <div className="pb-2">
          <CodeBlock source={text.replace(/\n$/, "")} lang={langFor(path)} startLine={line} />
          <p className="px-4 pt-1 font-sans text-caption text-ink-3">
            {text ? "Unchanged here but for what both sides share" : "Removes these lines"}
          </p>
        </div>
      )}
    </section>
  );
}
