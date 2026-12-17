import assert from "node:assert/strict";
import { test } from "node:test";
import { summary } from "./native-summary.mjs";

const empty = { launch: [], session: [], profiles: [], windows: [], journeys: [], frames: [] };

test("the five-URL launch summary accounts for every local fixture and its process tree", () => {
  const rows = Object.fromEntries(summary({
    ...empty,
    launch: [{ t0: 1000, firstPaint: 120, memory: { totalMB: 400, processes: 8 }, urls: [1, 2, 3, 4, 5].map((n) => ({ fcp: 1000 + n * 10 })) }],
  }).map((row) => [row.name, row]));
  assert.equal(rows["five local URLs: memory (phys_footprint)"].median, 400);
  assert.equal(rows["five local URLs: process count"].median, 8);
  for (let i = 1; i <= 5; i++) {
    const row = rows[`five local URLs: fixture ${i} first contentful paint`];
    assert.equal(row.n, 1);
    assert.equal(row.values[0], i * 10);
  }
});

test("sleep/wake and synthetic summaries retain sample counts, medians, and individual samples", () => {
  const rows = Object.fromEntries(summary({
    ...empty,
    sleepwake: [
      { before: { totalMB: 500, processes: 12 }, after: { totalMB: 300, processes: 6 }, wakeToFcp: 90 },
      { before: { totalMB: 510, processes: 12 }, after: { totalMB: 310, processes: 6 }, wakeToFcp: 110 },
    ],
    synthetic: [{ dom: [3, 1, 2], javascript: [8, 4, 6] }],
  }).map((row) => [row.name, row]));
  assert.equal(rows["select sleeping tab → first contentful paint"].n, 2);
  assert.equal(rows["select sleeping tab → first contentful paint"].median, 100);
  assert.deepEqual(rows["synthetic: construct 10,000 DOM elements"].values, [3, 1, 2]);
  assert.equal(rows["synthetic: construct 10,000 DOM elements"].median, 2);
  assert.deepEqual(rows["synthetic: fixed JavaScript loop"].values, [8, 4, 6]);
  assert.equal(rows["synthetic: fixed JavaScript loop"].n, 3);
});

test("the regular multi-tab memory summary reports process counts beside footprint", () => {
  const rows = Object.fromEntries(summary({
    ...empty,
    session: [{ memory: Object.fromEntries([["tabs1", 200, 4], ["tabs10", 350, 9], ["tabs20", 500, 15], ["closed", 220, 5]].map(([key, totalMB, processes]) => [key, { totalMB, processes, kinds: { browser: totalMB } }])), heap: {}, idle: {}, tabSwitch: [], newTab: [], newWindow: [], throttled: {} }],
  }).map((row) => [row.name, row]));
  assert.equal(rows["processes, 1 tab(s)"].median, 4);
  assert.equal(rows["processes, 20 tab(s)"].median, 15);
});
