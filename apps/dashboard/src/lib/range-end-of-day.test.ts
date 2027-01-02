import assert from "node:assert/strict";
import { test } from "node:test";
import { activeSummary, countByDay, type DailyRow } from "../server/sections/users.ts";
import { dayBuckets } from "../server/series.ts";
import { DATA_START_MS, windowFor } from "./range.ts";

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

test("every range and previous period stay aligned in the last minutes", () => {
  const endOfDay = Date.UTC(2026, 11, 10, 23, 57);
  const expectedEnd = Date.UTC(2026, 11, 11) - 1;

  const month = windowFor("30d", "UTC", endOfDay);
  assert.equal(month.buckets.length, 30);
  assert.equal(month.buckets[0], Date.UTC(2026, 10, 11));
  assert.equal(month.buckets[29], Date.UTC(2026, 11, 10));
  assert.equal(month.end, expectedEnd);
  assert.equal(month.prevStart, Date.UTC(2026, 9, 12));

  const quarter = windowFor("90d", "UTC", endOfDay);
  assert.equal(quarter.buckets.length, 90);
  assert.equal(quarter.buckets[0], Date.UTC(2026, 8, 12));
  assert.equal(quarter.buckets[89], Date.UTC(2026, 11, 10));
  assert.equal(quarter.end, expectedEnd);
  assert.equal(quarter.prevStart, Date.UTC(2026, 5, 14));

  const all = windowFor("all", "UTC", endOfDay);
  assert.equal(all.buckets[0], DATA_START_MS);
  assert.equal(all.buckets.at(-1), Date.UTC(2026, 11, 10));
  assert.equal(all.end, expectedEnd);
  assert.equal(all.prevStart, null);

  const midDayHour = windowFor("24h", "UTC", Date.UTC(2026, 11, 10, 14, 57));
  assert.equal(midDayHour.end, Date.UTC(2026, 11, 10, 15) - 1);
  assert.equal(midDayHour.prevStart, Date.UTC(2026, 11, 8, 15));

  const lastHour = windowFor("24h", "UTC", endOfDay);
  assert.equal(lastHour.buckets.length, 24);
  assert.equal(lastHour.buckets[0], Date.UTC(2026, 11, 10, 0));
  assert.equal(lastHour.buckets[23], Date.UTC(2026, 11, 10, 23));
  assert.equal(lastHour.end, expectedEnd);
  assert.equal(lastHour.prevStart, Date.UTC(2026, 11, 9, 0));
});

test("non-UTC zones stay on their local day and hour in the last five minutes", () => {
  const laEnd = Date.UTC(2026, 11, 11, 7, 57);
  const laWeek = windowFor("7d", "America/Los_Angeles", laEnd);
  assert.equal(laWeek.buckets.length, 7);
  assert.equal(laWeek.buckets[6], Date.UTC(2026, 11, 10, 8));
  const laDay = windowFor("24h", "America/Los_Angeles", laEnd);
  assert.equal(laDay.buckets.length, 24);
  assert.equal(laDay.buckets[23], Date.UTC(2026, 11, 11, 7));

  const laFallBack = windowFor("7d", "America/Los_Angeles", Date.UTC(2026, 10, 2, 7, 57));
  assert.equal(laFallBack.buckets.length, 7);
  assert.equal(laFallBack.buckets[6], Date.UTC(2026, 10, 1, 7));

  const kolkataWeek = windowFor("7d", "Asia/Kolkata", Date.UTC(2026, 11, 10, 18, 27));
  assert.equal(kolkataWeek.buckets.length, 7);
  assert.equal(kolkataWeek.buckets[6], Date.UTC(2026, 11, 9, 18, 30));

  const kolkataDay = windowFor("24h", "Asia/Kolkata", Date.UTC(2026, 11, 10, 10, 27));
  assert.equal(kolkataDay.buckets.length, 24);
  assert.equal(kolkataDay.buckets[23], Date.UTC(2026, 11, 10, 9, 30));

  const kathmanduWeek = windowFor("7d", "Asia/Kathmandu", Date.UTC(2026, 11, 10, 18, 12));
  assert.equal(kathmanduWeek.buckets.length, 7);
  assert.equal(kathmanduWeek.buckets[6], Date.UTC(2026, 11, 9, 18, 15));
});

test("windows stay identical within a five-minute quantum and advance at midnight", () => {
  const beforeTimes = [
    Date.UTC(2026, 11, 10, 23, 55, 0, 0),
    Date.UTC(2026, 11, 10, 23, 57, 0, 0),
    Date.UTC(2026, 11, 10, 23, 59, 59, 999),
  ];
  const baseWeek = windowFor("7d", "UTC", beforeTimes[0]);
  const baseDay = windowFor("24h", "UTC", beforeTimes[0]);
  for (const at of beforeTimes.slice(1)) {
    assert.deepEqual(windowFor("7d", "UTC", at), baseWeek);
    assert.deepEqual(windowFor("24h", "UTC", at), baseDay);
  }

  const afterTimes = [
    Date.UTC(2026, 11, 11, 0, 0, 0, 0),
    Date.UTC(2026, 11, 11, 0, 0, 0, 1),
    Date.UTC(2026, 11, 11, 0, 4, 59, 999),
  ];
  const nextWeek = windowFor("7d", "UTC", afterTimes[0]);
  assert.equal(nextWeek.buckets[6], Date.UTC(2026, 11, 11));
  assert.equal(nextWeek.end, Date.UTC(2026, 11, 11, 0, 5) - 1);
  assert.equal(nextWeek.prevStart, Date.UTC(2026, 10, 28, 23, 55));
  for (const at of afterTimes.slice(1)) {
    assert.deepEqual(windowFor("7d", "UTC", at), nextWeek);
  }
});

test("daily consumers keep today, yesterday, week and month at day end", () => {
  const w = windowFor("7d", "UTC", Date.UTC(2026, 11, 10, 23, 57));
  const days = dayBuckets(w.start, w.end);
  assert.equal(days.length, 7);
  assert.equal(days.at(-1), Date.UTC(2026, 11, 10));

  const row = (day: number, count: number, first = 0): DailyRow => ({
    day,
    dim: "all",
    key: "",
    count,
    first,
    weekly: count,
    monthly: count,
  });
  const daily: DailyRow[] = [
    row(Date.UTC(2026, 11, 9), 40),
    row(Date.UTC(2026, 11, 10), 25, 3),
    row(Date.UTC(2026, 11, 13), 18),
    row(Date.UTC(2026, 11, 31), 12),
  ];

  const byDay = countByDay(daily, [], w.end);
  assert.equal(byDay.at(-1)?.day, Date.UTC(2026, 11, 10));
  const summary = activeSummary(byDay, w.end);
  assert.deepEqual(summary.today, { dau: 25, newInstalls: 3 });
  assert.equal(summary.yesterday?.day, Date.UTC(2026, 11, 9));
  assert.equal(summary.yesterday?.dau, 40);

  const sundayWindow = windowFor("7d", "UTC", Date.UTC(2026, 11, 13, 23, 57));
  const sundaySummary = activeSummary(countByDay(daily, [], sundayWindow.end), sundayWindow.end);
  assert.equal(sundaySummary.wau.since, Date.UTC(2026, 11, 7));
  assert.equal(sundaySummary.wau.value, 83);

  const yearEndWindow = windowFor("7d", "UTC", Date.UTC(2026, 11, 31, 23, 57));
  const yearEndSummary = activeSummary(countByDay(daily, [], yearEndWindow.end), yearEndWindow.end);
  assert.equal(yearEndSummary.mau.since, Date.UTC(2026, 11, 1));
  assert.equal(yearEndSummary.mau.value, 95);
});
