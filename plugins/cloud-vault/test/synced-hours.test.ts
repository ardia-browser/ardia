import assert from "node:assert/strict";
import { test } from "node:test";

import { syncLabel } from "../src/mask.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

test("the last sync is given in hours once an hour has passed", () => {
  const ago = (ms: number) => syncLabel(1, 0, 1 + ms);
  assert.equal(ago(0), "Synced just now");
  assert.equal(ago(30_000), "Synced just now");
  assert.equal(ago(MINUTE - 1), "Synced just now");
  assert.equal(ago(MINUTE), "Synced 1 min ago");
  assert.equal(ago(59 * MINUTE), "Synced 59 min ago");
  assert.equal(ago(HOUR - 1), "Synced 59 min ago");
  assert.equal(ago(HOUR), "Synced 1 hr ago");
  assert.equal(ago(2 * HOUR - 1), "Synced 1 hr ago");
  assert.equal(ago(2 * HOUR), "Synced 2 hr ago");
  assert.equal(ago(3 * HOUR + 20 * MINUTE), "Synced 3 hr ago");
  assert.equal(ago(24 * HOUR), "Synced 24 hr ago");
  assert.equal(ago(48 * HOUR + 59 * MINUTE), "Synced 48 hr ago");
});

test("syncLabel handles clock skew, zero and null timestamps, and pending changes", () => {
  assert.equal(syncLabel(10_000, 0, 9_999), "Synced just now");
  assert.equal(syncLabel(10_000, 0, 10_000 - 30_000), "Synced just now");
  assert.equal(syncLabel(10_000, 0, 10_000 - 2 * HOUR), "Synced just now");
  assert.equal(syncLabel(0, 0, 0), "Synced just now");
  assert.equal(syncLabel(0, 0, 2 * HOUR), "Synced 2 hr ago");
  assert.equal(syncLabel(null, 0, 1_000), "Not synced yet");
  assert.equal(syncLabel(null, 1, 1_000), "1 change waiting to sync");
  assert.equal(syncLabel(1, 2, 1 + 3 * HOUR), "2 changes waiting to sync");
});
