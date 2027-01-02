import assert from "node:assert/strict";
import { test } from "node:test";
import { formatDuration, formatMs } from "./format.ts";

test("rounded milliseconds carry into seconds", () => {
  assert.equal(formatMs(999.49), "999 ms");
  assert.equal(formatMs(999.5), "1.0 s");
  assert.equal(formatMs(999.6), "1.0 s");
  assert.equal(formatMs(10_000), "10 s");
});

test("replay lengths keep seconds below an hour and carry rounded minutes into hours", () => {
  assert.equal(formatDuration(59), "59 s");
  assert.equal(formatDuration(60), "1 min");
  assert.equal(formatDuration(3599), "59 min 59 s");
  assert.equal(formatDuration(3600), "1 h");
  assert.equal(formatDuration(7169), "1 h 59 min");
  assert.equal(formatDuration(7170), "2 h");
  assert.equal(formatDuration(7199), "2 h");
  assert.equal(formatDuration(7230), "2 h 1 min");
});
