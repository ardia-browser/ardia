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

test("plain arrays of primitives and single items omit empty field lists and singularize item", () => {
  expect(shown("[1, true, null]")).toBe("[1] #x (json, 15 chars): a list of 3\n    main list (the block itself): 3 items");
  expect(shown('["a"]')).toBe("[1] #x (json, 5 chars): a list of 1\n    main list (the block itself): 1 item");
});

test("nested arrays omit empty field lists and are not chosen as object main lists", () => {
  expect(shown("[[1, 2], [3, 4]]")).toBe("[1] #x (json, 16 chars): a list of 2\n    main list (the block itself): 2 items");
  expect(shown("[[]]")).toBe("[1] #x (json, 4 chars): a list of 1\n    main list (the block itself): 1 item");
  expect(shown('{"matrix": [[1, 2], [3, 4]]}')).toBe("[1] #x (json, 28 chars): keys matrix");
});

test("empty arrays and empty objects omit empty key and field lists", () => {
  expect(shown("[]")).toBe("[1] #x (json, 2 chars): a list of 0");
  expect(shown('{"items": []}')).toBe("[1] #x (json, 13 chars): keys items");
  expect(shown("{}")).toBe("[1] #x (json, 2 chars)");
  expect(shown("[{}, {}]")).toBe("[1] #x (json, 8 chars): a list of 2\n    main list (the block itself): 2 items");
  expect(shown("[{}]")).toBe("[1] #x (json, 4 chars): a list of 1\n    main list (the block itself): 1 item");
  expect(shown('{"items": [{}, {}]}')).toBe("[1] #x (json, 19 chars): keys items\n    main list items: 2 items");
});

test("blank keys and fields are filtered out before formatting summaries", () => {
  expect(shown('{"": 1}')).toBe("[1] #x (json, 7 chars)");
  expect(shown('{"": 1, "a": 2}')).toBe("[1] #x (json, 15 chars): keys a");
  expect(shown('[{"": 1}]')).toBe("[1] #x (json, 9 chars): a list of 1\n    main list (the block itself): 1 item");
  expect(shown('[{"": 1, "id": 2}]')).toBe("[1] #x (json, 18 chars): a list of 1\n    main list (the block itself): 1 item with id");
});

test("singular items, nested fields, and key or field previews format accurately", () => {
  expect(shown('[{"id": 1}]')).toBe("[1] #x (json, 11 chars): a list of 1\n    main list (the block itself): 1 item with id");
  expect(shown('{"items": [{"id": 1}]}')).toBe("[1] #x (json, 22 chars): keys items\n    main list items: 1 item with id");
  expect(shown('[{"user": {"name": "a", "age": 1}}]')).toBe("[1] #x (json, 35 chars): a list of 1\n    main list (the block itself): 1 item with user.name, user.age");
  expect(shown('[{"f1":1,"f2":2,"f3":3,"f4":4,"f5":5,"f6":6,"f7":7,"f8":8,"f9":9}]')).toBe(
    "[1] #x (json, 66 chars): a list of 1\n    main list (the block itself): 1 item with f1, f2, f3, f4, f5, f6, f7, f8 …",
  );
  expect(shown('{"k1":1,"k2":2,"k3":3,"k4":4,"k5":5,"k6":6,"k7":7,"k8":8,"k9":9,"k10":10,"k11":11,"k12":12,"k13":13}')).toBe(
    "[1] #x (json, 100 chars): keys k1, k2, k3, k4, k5, k6, k7, k8, k9, k10, k11, k12 …",
  );
});
