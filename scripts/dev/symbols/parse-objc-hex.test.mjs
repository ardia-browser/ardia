import assert from "node:assert/strict";
import test from "node:test";
import { parseObjc } from "./stripped.mjs";

test("parseObjc parses both lowercase and uppercase hexadecimal addresses", () => {
  const map = parseObjc("    0x100001a20  -[Foo alpha]\n    0x100001B30  +[Bar beta]", 0x100000000);
  assert.equal(map.get(0x1a20), "-[Foo alpha]");
  assert.equal(map.get(0x1b30), "+[Bar beta]");
  assert.equal(map.size, 2);
});
