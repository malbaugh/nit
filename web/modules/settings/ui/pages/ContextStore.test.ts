import { expect, test } from "bun:test";
import { programLine, sizeOf } from "./ContextStore";

const call = (tool: string, failed: string | null = null) => ({ tool, input: {}, ms: 5, failed });

test("a program is said by its calls, by tool, what failed and how long it took", () => {
  expect(programLine({ calls: [], ms: 40 })).toBe("No tool calls · 0.0 s");
  expect(programLine({ calls: [call("diff")], ms: 1200 })).toBe("1 tool call: diff 1 · 1.2 s");
  expect(programLine({ calls: [call("diff"), call("symbol"), call("symbol", "symbol: no such name")], ms: 3456 })).toBe(
    "3 tool calls: diff 1, symbol 2 (1 failed) · 3.5 s",
  );
});

test("sizes read as KB below a MB, and never as nothing", () => {
  expect(sizeOf(10)).toBe("1 KB");
  expect(sizeOf(300 * 1024)).toBe("300 KB");
  expect(sizeOf(3.5 * 1024 * 1024)).toBe("3.5 MB");
});
