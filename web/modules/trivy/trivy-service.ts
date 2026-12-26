import { Cause, Effect, Exit } from "effect";
import { indexBy, oncePer } from "~/shared/lib/memo";
import { counted } from "~/shared/lib/words";
import { reasonOf, type TrivyFinding, type TrivyLevel, type TrivyScan } from "~/shared/server/answers";
import type { api } from "~/shared/server/api";
import type { TrivyVerdict } from "~/shared/server/wire";
import { createServiceId, type IStore } from "~/shared/state/service";

export type TrivyServer = Pick<typeof api, "scanTrivy">;

/**
 * Trivy, built into nit: the server scans each review as it loads and keeps the scan by its
 * patch; this keeps the page's copy and asks for a scan again. Its findings are drawn in the
 * status bar (`ui/TrivyStatus.tsx`) and on the diff's lines (`ui/TrivyNote.tsx`).
 */
export interface ITrivyService {
  /** The review's scan as it stands, started on the server when its patch has none. */
  load(): Promise<void>;
  /** Scans again now, even when this patch's scan is kept, and opens what it finds. */
  scan(): Promise<void>;
  /** You said yes: Trivy downloads its database, then scans. */
  download(): Promise<void>;
  /** A scan's news from the live connection. */
  handleEvent(scan: TrivyScan): void;
  /** Opens or closes the findings in the status bar. */
  show(open: boolean): void;
}

export const ITrivyService = createServiceId<ITrivyService>("trivyService");

type TrivyState = { trivy: TrivyScan | null; trivyOpen: boolean };

export class TrivyService implements ITrivyService {
  private readonly _ask: (again: boolean, download?: boolean) => Effect.Effect<TrivyScan | null, unknown>;

  constructor(
    private readonly _state: IStore<TrivyState>,
    private readonly _server: TrivyServer,
  ) {
    const server = this._server;
    this._ask = Effect.fn("Trivy.scan")(function* (again: boolean, download = false) {
      yield* Effect.annotateCurrentSpan("trivy.again", again);
      yield* Effect.annotateCurrentSpan("trivy.download", download);
      const { scan } = yield* server.scanTrivy(again, download);
      if (scan) yield* Effect.annotateCurrentSpan("trivy.state", scan.state);
      return scan;
    });
  }

  async load() {
    this._put(await Effect.runPromise(this._ask(false)));
  }

  scan() {
    return this._scan(true, false);
  }

  download() {
    return this._scan(false, true);
  }

  private async _scan(again: boolean, download: boolean) {
    this._state.set({ trivyOpen: true });
    const asked = await Effect.runPromiseExit(this._ask(again, download));
    if (Exit.isSuccess(asked)) this._put(asked.value);
    else {
      const now = this._state.get().trivy;
      this._put({
        seq: (now?.seq ?? 0) + 1,
        state: "failed",
        key: now?.key ?? "",
        startedAt: Date.now(),
        tookMs: null,
        findings: [],
        outside: 0,
        error: `nit couldn't ask for a scan: ${reasonOf(Cause.squash(asked.cause))}`,
      });
    }
  }

  handleEvent(scan: TrivyScan) {
    this._put(scan);
  }

  show(open: boolean) {
    this._state.set({ trivyOpen: open });
  }

  /** Keeps `scan` unless the page has later news: a fast scan's end can pass the answer that started it. */
  private _put(scan: TrivyScan | null) {
    const now = this._state.get().trivy;
    if (scan && !(now && scan.seq < now.seq)) this._state.set({ trivy: scan });
  }
}

export const LEVEL_WORDS: Record<TrivyLevel, string> = {
  critical: "Critical",
  high: "High",
  medium: "Medium",
  low: "Low",
};

/** The colour of a finding's severity, and of the status bar's count, by the worst finding. */
export const LEVEL_INK: Record<TrivyLevel, string> = {
  critical: "text-red-ink",
  high: "text-red-ink",
  medium: "text-orange-ink",
  low: "text-ink-3",
};

/** "3 findings: 1 critical, 2 high". */
export function countOf(findings: readonly TrivyFinding[]) {
  const n = findings.length;
  if (!n) return "No findings";
  const counts: Record<TrivyLevel, number> = { critical: 0, high: 0, medium: 0, low: 0 };
  for (const f of findings) counts[f.severity]++;
  const by = (["critical", "high", "medium", "low"] as const)
    .filter((l) => counts[l] > 0)
    .map((l) => `${counts[l]} ${l}`);
  return `${counted(n, "finding")}: ${by.join(", ")}`;
}

/** The findings on one file's lines, by the line their notes sit under (their last). */
export function notesOf(findings: readonly TrivyFinding[], path: string) {
  const byEnd = new Map<number, TrivyFinding[]>();
  for (const f of findings) {
    if (f.path !== path) continue;
    const at = byEnd.get(f.end);
    if (at) at.push(f);
    else byEnd.set(f.end, [f]);
  }
  return byEnd;
}

const verdictKey = (v: Pick<TrivyVerdict, "path" | "rule">) => `${v.path}\0${v.rule}`;
const verdictsByKey = oncePer((verdicts: readonly TrivyVerdict[]) => indexBy(verdicts, verdictKey));

/** The co-review's word on `f`, if it gave one. */
export const verdictOf = (verdicts: readonly TrivyVerdict[] | undefined, f: TrivyFinding) =>
  (verdicts && verdictsByKey(verdicts).get(verdictKey(f))) ?? null;

/** The findings that matter here first, then those not judged, then those that don't apply; worst first within each. */
export function byVerdict(findings: readonly TrivyFinding[], verdicts: readonly TrivyVerdict[] | undefined) {
  const rank = (f: TrivyFinding) => {
    const v = verdictOf(verdicts, f);
    return v === null ? 1 : v.matters ? 0 : 2;
  };
  // Ranked once each, not in the comparator; the sort is stable, so equals keep their order.
  return findings
    .map((f) => ({ f, rank: rank(f) }))
    .sort((a, b) => a.rank - b.rank)
    .map(({ f }) => f);
}

/** "2 matter here, 5 don't apply", by the co-review; null when it judged none of them. */
export function verdictsSaid(findings: readonly TrivyFinding[], verdicts: readonly TrivyVerdict[] | undefined) {
  let matter = 0;
  let not = 0;
  for (const f of findings) {
    const v = verdictOf(verdicts, f);
    if (v) v.matters ? matter++ : not++;
  }
  if (!matter && !not) return null;
  const parts = [
    matter ? `${counted(matter, "matters", "matter")} here` : null,
    not ? `${counted(not, "doesn't", "don't")} apply` : null,
  ].filter(Boolean);
  return `The co-review says ${parts.join(", ")}`;
}
