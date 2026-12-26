import { expect, test } from "bun:test";
import { layerOf, placeOf, ROWS } from "./key-places";

const board = ROWS.flat();
const us = new Map<string, string>();

test("every row of the board is as wide as the others", () => {
  expect(ROWS.map((row) => row.reduce((n, c) => n + c.span, 0))).toEqual([60, 60, 60, 60]);
});

test("a shortcut lands on its key, in the layer of what is held", () => {
  expect(placeOf("c", us, board)).toEqual({ code: "KeyC", layer: "" });
  expect(placeOf("C", us, board)).toEqual({ code: "KeyC", layer: "Shift" });
  expect(placeOf("Mod+Shift+f", us, board)).toEqual({ code: "KeyF", layer: layerOf(["Shift", "Mod"]) });
  expect(placeOf("g d", us, board)).toEqual({ code: "KeyD", layer: "g " });
  expect(placeOf("?", us, board)).toEqual({ code: "Slash", layer: "Shift" });
  expect(placeOf("F1", us, board)).toBeNull();
});

test("a keyboard that prints other letters has its shortcuts where it prints them", () => {
  const german = new Map([
    ["KeyY", "z"],
    ["KeyZ", "y"],
    ["Slash", "-"],
  ]);
  expect(placeOf("z", german, board)?.code).toBe("KeyY");
  // No guess at where a sign is once its key prints another.
  expect(placeOf("?", german, board)).toBeNull();
});
