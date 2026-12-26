import type { Symbol as Sym } from "~/shared/server/code";

/**
 * A file's scopes, outermost first (by first line, the longer first), indexed by how far down each
 * range of them reaches: the scope a line is in is found by halving, not by going over every
 * function of a long file at each scroll. A scope's first line is never below its name's line.
 */
export class Scopes {
  readonly sorted: readonly Sym[];
  /** A segment tree over `sorted`: for each node, the furthest line its scopes reach. */
  private readonly _reach: number[];
  private readonly _leaves: number;

  constructor(symbols: readonly Sym[]) {
    this.sorted = symbols.toSorted((a, b) => a.line - b.line || b.endLine - a.endLine);
    let leaves = 1;
    while (leaves < this.sorted.length) leaves *= 2;
    this._leaves = leaves;
    this._reach = new Array<number>(2 * leaves).fill(Number.NEGATIVE_INFINITY);
    for (const [i, s] of this.sorted.entries()) this._reach[leaves + i] = s.endLine;
    for (let i = leaves - 1; i > 0; i--) this._reach[i] = Math.max(this._reach[2 * i], this._reach[2 * i + 1]);
  }

  /** The outermost scope that starts below line `after` and holds `line`, of those that `fit`. */
  first(after: number, line: number, fits: (s: Sym) => boolean): Sym | undefined {
    const to = this._startingBy(line);
    for (let i = this._find(this._startingBy(after), to, line, true); i !== -1; i = this._find(i + 1, to, line, true))
      if (fits(this.sorted[i])) return this.sorted[i];
    return undefined;
  }

  /** The innermost scope that holds `line`, of those that `fit`. */
  last(line: number, fits: (s: Sym) => boolean): Sym | undefined {
    for (let i = this._find(0, this._startingBy(line), line, false); i !== -1; i = this._find(0, i, line, false))
      if (fits(this.sorted[i])) return this.sorted[i];
    return undefined;
  }

  /** How many scopes start at or above `line`. */
  private _startingBy(line: number) {
    let [lo, hi] = [0, this.sorted.length];
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.sorted[mid].line <= line) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  /** The first (or with `forward` false, the last) index in [from, to) whose scope reaches `line`; -1 for none. */
  private _find(from: number, to: number, line: number, forward: boolean, node = 1, lo = 0, hi = this._leaves): number {
    if (hi <= from || to <= lo || this._reach[node] < line) return -1;
    if (hi - lo === 1) return lo;
    const mid = (lo + hi) >>> 1;
    const left = () => this._find(from, to, line, forward, 2 * node, lo, mid);
    const right = () => this._find(from, to, line, forward, 2 * node + 1, mid, hi);
    if (forward) {
      const found = left();
      return found !== -1 ? found : right();
    }
    const found = right();
    return found !== -1 ? found : left();
  }
}
