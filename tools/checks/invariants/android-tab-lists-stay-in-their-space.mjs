import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const everySpace = (source) => [...source.matchAll(/\bopen\s*\.\s*(?:filter|filterNot|count)\s*\{([^}]*)\}|\bopen\s*\.\s*size\b/g)]
  .filter(([, body]) => !body?.includes("holds("))
  .map(([found]) => found);

test("Android lists and counts only the current Space's tabs (#13883)", () => {
  assert.equal(everySpace("snapshot.open.filter { !it.isPrivate }").length, 1);
  assert.equal(everySpace("snapshot.open.count { !it.isPrivate }").length, 1);
  assert.equal(everySpace("snapshot.open.size").length, 1);
  assert.equal(everySpace("open.filter { !it.isPrivate && spaces.holds(it.spaceId) }").length, 0);
  const sources = files("apps/android/app/src/main", (path) => path.endsWith(".kt"));
  assert.ok(sources.length > 100);
  assert.deepEqual(sources.flatMap((path) => everySpace(read(path)).map((found) => `${path}: ${found}`)), []);
});
