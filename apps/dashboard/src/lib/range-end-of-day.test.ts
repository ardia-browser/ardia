import assert from "node:assert/strict";
import { test } from "node:test";
import { windowFor } from "./range.ts";

test("the last minutes of a day still chart that day, not tomorrow", () => {
  const week = windowFor("7d", "UTC", Date.UTC(2026, 11, 10, 23, 57));
  assert.equal(week.buckets.length, 7);
  assert.equal(week.buckets[0], Date.UTC(2026, 11, 4));
  assert.equal(week.buckets[6], Date.UTC(2026, 11, 10));
  assert.equal(week.end, Date.UTC(2026, 11, 11) - 1);
  assert.equal(week.prevStart, Date.UTC(2026, 10, 27));
});

test("the last minutes of an hour still chart that hour, not the next", () => {
  const day = windowFor("24h", "UTC", Date.UTC(2026, 11, 10, 14, 57));
  assert.equal(day.buckets.length, 24);
  assert.equal(day.buckets[0], Date.UTC(2026, 11, 9, 15));
  assert.equal(day.buckets[23], Date.UTC(2026, 11, 10, 14));
});

test("a new day starts its own bucket at midnight", () => {
  const week = windowFor("7d", "UTC", Date.UTC(2026, 11, 11));
  assert.equal(week.buckets.length, 7);
  assert.equal(week.buckets[6], Date.UTC(2026, 11, 11));
});
