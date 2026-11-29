import assert from "node:assert/strict";
import { test } from "node:test";
import { recoverTerminatedRenderer } from "./rendererRecovery.ts";

test("a terminated page gets one recovery attempt per minute, even if reload fails", async () => {
  let attempts = 0;
  const handle = { async reload() { attempts++; throw new Error("view closed"); } };
  const term = { reason: "killed", code: 15 };
  assert.equal(recoverTerminatedRenderer(term, undefined, null, 0), null);
  for (const crash of [{ reason: "crashed", code: 15 }, { reason: "killed", code: 9 }]) {
    assert.equal(recoverTerminatedRenderer(crash, handle, null, 0), null);
  }
  const first = recoverTerminatedRenderer(term, handle, null, 0);
  assert.equal(first, 0);
  assert.equal(recoverTerminatedRenderer(term, handle, first, 59_999), first);
  assert.equal(attempts, 1);
  assert.equal(recoverTerminatedRenderer(term, handle, first, 60_000), 60_000);
  assert.equal(attempts, 2);
});
