import assert from "node:assert/strict";
import test from "node:test";
import { summarize } from "./job.mjs";

test("summarize tallies Object.prototype property names as own numeric counts", () => {
  const res = summarize([
    { image: "toString", source: "dsym", uuid: "u1" },
    { image: "constructor", source: "dsym", uuid: "u2" },
    { image: "__proto__", source: "toString", uuid: "u3" },
  ]);
  assert.equal(res.byImage.toString, 1);
  assert.equal(Object.hasOwn(res.byImage, "toString"), true);
  assert.equal(res.byImage.constructor, 1);
  assert.equal(Object.hasOwn(res.byImage, "__proto__"), true);
  assert.equal(Object.getOwnPropertyDescriptor(res.byImage, "__proto__")?.value, 1);
  assert.equal(res.bySource.toString, 1);
});
