import { expect, test } from "bun:test";
import { readChoices } from "./homeChoices";

const kept = (text: string | null) => readChoices({ getItem: () => text });

test("the repositories you archived are read back, and anything else kept there is as if nothing was", () => {
  expect(kept('{"archived":["acme/nit"],"folded":true}')).toEqual({ archived: ["acme/nit"], folded: true });
  for (const text of [null, "", "{", "7", '{"archived":"acme/nit"}'])
    expect(kept(text)).toEqual({ archived: [], folded: false });
  expect(kept('{"archived":["acme/nit",3]}').archived).toEqual(["acme/nit"]);
});
