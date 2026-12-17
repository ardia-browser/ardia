import assert from "node:assert/strict";
import { test } from "node:test";
import { measureMerge, seed, summary, usageDelta } from "./merge-windows.mjs";

test("both workloads start with the destination and an awake source page selected", () => {
  for (const n of [10, 50, 100, 250, 500]) for (const asleep of [0, 0.9 * n]) {
    const session = seed("http://127.0.0.1:8080", n, asleep);
    assert.equal(session.windows[1].tabIds.length, n);
    assert.equal(session.tabs.filter(t => t.page?.kind === "asleep").length, asleep);
    assert.equal(new Set(session.tabs.map(t => t.url)).size, n + 1);
    for (const win of session.windows) {
      const tab = session.tabs.find(t => t.id === win.activeTabIds.default);
      assert.equal(tab.windowId, win.id);
      assert.notEqual(tab.page?.kind, "asleep");
    }
  }
});

const sample = (pid, ms, reaped = 0) => ({ pid, cpuNs: ms * 1e6, reapedCpuNs: reaped * 1e6, footprint: 128 });

test("CPU includes new children and subtracts pre-merge work of a reaped subtree", () => {
  const before = [sample(2, 10, 4), sample(3, 5, 2)];
  const after = [sample(2, 13, 12), sample(4, 6)];
  assert.deepEqual(usageDelta(before, after), { cpuMs: 10, exited: 1, beforeBytes: 256, afterBytes: 256 });
});

test("CPU includes helpers born and reaped entirely between samples", () => {
  assert.equal(usageDelta([sample(2, 1, 4)], [sample(2, 3, 9)]).cpuMs, 7);
});

test("an incomplete CPU sample cannot report a negative time", () => {
  assert.throws(() => usageDelta([sample(2, 1), sample(3, 10)], [sample(2, 3)]), /incomplete/);
});

test("speedup compares medians and reports elapsed spread", () => {
  const rows = [12, 14, 100].flatMap((ms, pair) => [
    { side: "base", elapsedMs: ms, cpuMs: [38, 40, 100][pair], exited: pair, beforeBytes: 1e6, afterBytes: 3e6, loads: [1], woken: ["page-1"], pair },
    { side: "fix", elapsedMs: 7, cpuMs: 10, exited: 0, beforeBytes: 1e6, afterBytes: 1e6, loads: [], woken: [], pair },
  ]);
  const result = summary(rows);
  assert.equal(result.speedup, 2);
  assert.equal(result.base.madMs, 2);
  assert.equal(result.base.cpuMadMs, 2);
  assert.equal(result.base.memoryDeltaMB, 2);
  assert.equal(result.base.exited, 3);
  assert.equal(result.savedMs, 30);
  assert.equal(result.savedPercent, 75);
  assert.equal(result.base.wakes, 3);
  assert.equal(result.fix.requests, 0);
});

test("a control timeout alone never counts as a completed merge", async () => {
  const ctl = { call: async () => ({ error: { message: "timeout" } }) };
  await assert.rejects(measureMerge(ctl), /timeout/);
  const closed = Promise.withResolvers();
  const measurement = measureMerge(ctl, closed, () => 10);
  closed.resolve(6010);
  const { elapsedMs, reply } = await measurement;
  assert.equal(elapsedMs, 6000);
  assert.equal((await reply).error.message, "timeout");
});

test("until-close timing waits for adoption completion after the source closes", async () => {
  const ctl = { call: async () => ({ error: { message: "timeout" } }) };
  const closed = Promise.withResolvers();
  const adopted = Promise.withResolvers();
  let time = 10;
  let completed = false;
  const measurement = measureMerge(ctl, closed, () => time, async () => {
    await adopted.promise;
    completed = true;
  });

  closed.resolve(20);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(completed, false);

  time = 35;
  adopted.resolve();
  const { elapsedMs } = await measurement;
  assert.equal(completed, true);
  assert.equal(elapsedMs, 25);
});

test("a source closed before the request invalidates the sample", async () => {
  const closed = Promise.withResolvers();
  closed.resolve(9);
  await assert.rejects(measureMerge({ call: async () => ({}) }, closed, () => 10), /before merge/);
});
