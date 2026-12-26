import { Cause, Effect, Exit } from "effect";
import { reasonOf, type TrivyFinding, type TrivyLevel, type TrivyScan } from "~/shared/server/answers";
import type { api } from "~/shared/server/api";
import { createServiceId, type IStore } from "~/shared/state/service";

export type TrivyServer = Pick<typeof api, "scanTrivy">;

/**
 * Trivy, built into nit: the server scans each review as it loads and keeps the scan by its
 * patch; this keeps the page's copy and asks for a scan again. Its findings are drawn in the
 * status bar (`ui/TrivyStatus.tsx`) and on the diff's lines (`ui/TrivyNotes.tsx`).
 */
export interface ITrivyService {
  /** The review's scan as it stands, started on the server when its patch has none. */
  load(): Promise<void>;
  /** Scans again now, even when this patch's scan is kept, and opens what it finds. */
  scan(): Promise<void>;
  /** A scan's news from the live connection. */
  handleEvent(scan: TrivyScan): void;
  /** Opens or closes the findings in the status bar. */
  show(open: boolean): void;
}

export const ITrivyService = createServiceId<ITrivyService>("trivyService");

type TrivyState = { trivy: TrivyScan | null; trivyOpen: boolean };

export class TrivyService implements ITrivyService {
  private readonly _ask: (again: boolean) => Effect.Effect<TrivyScan | null, unknown>;

  constructor(
    private readonly _state: IStore<TrivyState>,
    private readonly _server: TrivyServer,
  ) {
    const server = this._server;
    this._ask = Effect.fn("Trivy.scan")(function* (again: boolean) {
      yield* Effect.annotateCurrentSpan("trivy.again", again);
      const { scan } = yield* server.scanTrivy(again);
      if (scan) yield* Effect.annotateCurrentSpan("trivy.state", scan.state);
      return scan;
    });
  }

  async load() {
    this._put(await Effect.runPromise(this._ask(false)));
  }

  async scan() {
    this._state.set({ trivyOpen: true });
    const asked = await Effect.runPromiseExit(this._ask(true));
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
  const by = (["critical", "high", "medium", "low"] as const)
    .map((l) => [findings.filter((f) => f.severity === l).length, l] as const)
    .filter(([c]) => c > 0)
    .map(([c, l]) => `${c} ${l}`);
  return `${n} ${n === 1 ? "finding" : "findings"}: ${by.join(", ")}`;
}

/** The findings on one file's lines, by the line their notes sit under (their last). */
export function notesOf(findings: readonly TrivyFinding[], path: string) {
  const byEnd = new Map<number, TrivyFinding[]>();
  for (const f of findings) {
    if (f.path !== path) continue;
    byEnd.set(f.end, [...(byEnd.get(f.end) ?? []), f]);
  }
  return byEnd;
}
