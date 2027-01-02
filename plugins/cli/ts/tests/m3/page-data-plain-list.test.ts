import { expect, test } from "bun:test";
import { blocksOf, summary } from "../../src/browse/read/pagedata.ts";

function shown(text: string): string {
  return summary(blocksOf([{ id: "x", type: "application/json", text }])[0]!);
}

test("a list of plain values is summed up without an empty field list", () => {
  expect(shown('["a", "b"]')).toBe("[1] #x (json, 10 chars): a list of 2\n    main list (the block itself): 2 items");
});

test("a list of objects still names its fields", () => {
  expect(shown('[{"id": 1}, {"id": 2}]')).toBe("[1] #x (json, 22 chars): a list of 2\n    main list (the block itself): 2 items with id");
});
