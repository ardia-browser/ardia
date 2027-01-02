import assert from "node:assert/strict";
import { test } from "node:test";

import { syncLabel } from "../src/mask.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

test("the last sync is given in hours once an hour has passed", () => {
  const ago = (ms: number) => syncLabel(1, 0, 1 + ms);
  assert.equal(ago(30_000), "Synced just now");
  assert.equal(ago(59 * MINUTE), "Synced 59 min ago");
  assert.equal(ago(HOUR), "Synced 1 hr ago");
  assert.equal(ago(3 * HOUR + 20 * MINUTE), "Synced 3 hr ago");
});
