import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const unhandled = (source) => [...source.matchAll(/\bfetchReference\b(?!\(\)\s*\.catch\()/g)].length;

test("the bot handles each replied-to message it can't fetch, so a deleted one never drops the rest (#21011)", () => {
  assert.equal(unhandled("await current.fetchReference();"), 1);
  assert.equal(unhandled("await current.fetchReference().catch(() => undefined);"), 0);
  const sources = files("apps/bot/src", (path) => path.endsWith(".ts") && !path.endsWith(".test.ts"));
  assert.ok(sources.some((path) => read(path).includes("fetchReference")));
  assert.deepEqual(sources.filter((path) => unhandled(read(path))), []);
});
