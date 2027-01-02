import assert from "node:assert/strict";
import { test } from "node:test";
import { safeNext } from "./safe-next.ts";

test("safeNext keeps same-origin relative paths and rejects protocol-relative or cross-origin URLs", () => {
  assert.equal(safeNext("/settings?tab=general#top"), "/settings?tab=general#top");
  assert.equal(safeNext("http://localhost/overview"), "/overview");
  assert.equal(safeNext("//evil.example/phish"), "/");
  assert.equal(safeNext("http://localhost//evil.example/phish"), "/");
  assert.equal(safeNext("///evil.example/phish"), "/");
  assert.equal(safeNext("/\\evil.example/phish"), "/");
  assert.equal(safeNext("https://evil.example/phish"), "/");
  assert.equal(safeNext(""), "/");
  assert.equal(safeNext(null), "/");
});
