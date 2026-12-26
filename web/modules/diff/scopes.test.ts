import { expect, test } from "bun:test";
import type { Symbol as Sym } from "~/shared/server/code";
import { Scopes } from "./scopes";

const scope = (line: number, endLine: number, nameLine = line): Sym =>
  ({ name: `s${line}-${endLine}`, kind: "function", line, endLine, nameLine }) as unknown as Sym;

test("in a file of 50,000 scopes the one a line is in is found as going over them all finds it", () => {
  // 10,000 classes of 4 methods each, one after another, each method's name a line below its start.
  const symbols: Sym[] = [];
  for (let c = 0; c < 10_000; c++) {
    const at = c * 20 + 1;
    symbols.push(scope(at, at + 18));
    for (let m = 0; m < 4; m++) symbols.push(scope(at + 1 + m * 4, at + 4 + m * 4, at + 2 + m * 4));
  }
  const scopes = new Scopes(symbols);
  const outer = (after: number, line: number) =>
    scopes.sorted.find((s) => s.line > after && s.nameLine < line && line <= s.endLine);
  const inner = (line: number) => scopes.sorted.findLast((s) => s.nameLine < line && line <= s.endLine);
  for (let line = 1; line <= 200_000; line += 1_237) {
    const fits = (s: Sym) => s.nameLine < line;
    expect(scopes.first(0, line, fits)).toBe(outer(0, line));
    const top = outer(0, line);
    if (top) expect(scopes.first(top.line, line, fits)).toBe(outer(top.line, line));
    expect(scopes.last(line, fits)).toBe(inner(line));
  }
});
