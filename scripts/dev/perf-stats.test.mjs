import assert from "node:assert/strict";
import { test } from "node:test";
import { perfReport, pickVersions, regressions, toRow } from "./perf-stats.mjs";
import { EVENTS, causesQuery, metricsQuery, newSignalsQuery, versionsQuery } from "./stats/perf-queries.mjs";

const NOW = Date.UTC(2026, 11, 31, 12);
const SINCE = NOW / 1000 - 7 * 86400;
const row = (version, metric, p95, installs = 100, os = "macOS") => toRow([version, os, metric, installs, p95 / 2, p95, p95 * 2, null]);

test("every query reads only the app's own rows, inside the window and never from a clock in the future", () => {
  const queries = [versionsQuery(SINCE), causesQuery(SINCE, ["0.2.53"]), newSignalsQuery(SINCE, ["0.2.53"]), ...Object.keys(EVENTS).map((e) => metricsQuery(e, SINCE, ["0.2.53"]))];
  for (const sql of queries) {
    assert.match(sql, /ServiceName = 'ardia-app' AND Lib = 'ardia-telemetry'/);
    assert.ok(sql.includes(`Timestamp >= toDateTime(${SINCE}, 'UTC') AND Timestamp <= now()`), sql);
  }
});

test("a metrics query reads every value as a number and names each metric once", () => {
  for (const event of Object.keys(EVENTS)) {
    const sql = metricsQuery(event, SINCE, ["0.2.53", "0.2.54-nightly.1"]);
    assert.ok(sql.includes(`Event = '${event}'`));
    assert.ok(sql.includes("AppVersion IN ('0.2.53', '0.2.54-nightly.1')"));
    assert.doesNotMatch(sql, /(?<!toFloat64OrNull\()LogAttributes\[/);
    for (const [name] of EVENTS[event]) assert.equal(sql.split(`('${name}', `).length, 2, name);
  }
});

test("a version that isn't one never reaches the SQL", () => {
  assert.throws(() => metricsQuery("perf_memory", SINCE, ["0.2.53') OR ('1"]), /not a version/);
});

test("the newest two nightlies and most used three stables are compared, without tiny builds", () => {
  const rows = [["0.2.53", "900"], ["0.2.52", "700"], ["0.2.51", "300"], ["0.2.50", "200"], ["0.3.0", "60"],
    ["0.2.54-nightly.10", "55"], ["0.2.54-nightly.9", "400"], ["0.2.54-nightly.2", "800"], ["0.2.54-nightly.11", "49"]];
  assert.deepEqual(pickVersions(rows), ["0.2.54-nightly.10", "0.2.54-nightly.9", "0.2.53", "0.2.52", "0.2.51"]);
});

test("a p95 more than 15% worse than the version before is flagged, 15% isn't, better isn't", () => {
  const flagged = (now) => regressions([row("0.2.53", "total_mb", now), row("0.2.52", "total_mb", 1000)]).length;
  assert.deepEqual([1151, 1150, 1000, 500].map(flagged), [1, 0, 0, 0]);
  const [found] = regressions([row("0.2.52", "total_mb", 1000), row("0.2.53", "total_mb", 1300)]);
  assert.deepEqual([found.version, found.previous, found.from, found.to], ["0.2.53", "0.2.52", 1000, 1300]);
});

test("fewer than 50 installs on either side flags nothing", () => {
  const flagged = (now, before) => regressions([row("0.2.53", "total_mb", 9000, now), row("0.2.52", "total_mb", 1000, before)]).length;
  assert.deepEqual([flagged(50, 50), flagged(49, 5000), flagged(5000, 49)], [1, 0, 0]);
});

test("nightlies compare with nightlies, stables with stables, and systems never mix", () => {
  assert.deepEqual(regressions([row("0.2.54-nightly.1", "total_mb", 9000), row("0.2.53", "total_mb", 1000)]), []);
  assert.deepEqual(regressions([row("0.2.53", "total_mb", 9000, 100, "Linux"), row("0.2.52", "total_mb", 1000)]), []);
  const nightlies = regressions([row("0.2.54-nightly.9", "total_mb", 1000), row("0.2.54-nightly.10", "total_mb", 2000)]);
  assert.deepEqual(nightlies.map((r) => r.previous), ["0.2.54-nightly.9"]);
});

test("a rise too small to matter isn't flagged, a rise from zero is", () => {
  assert.equal(regressions([row("0.2.53", "stalls", 2), row("0.2.52", "stalls", 1)]).length, 0);
  assert.equal(regressions([row("0.2.53", "stalls", 3), row("0.2.52", "stalls", 0)]).length, 1);
});

test("a new field is compared only when its unit says higher is worse", () => {
  const pair = (name) => regressions([row("0.2.53", name, 200), row("0.2.52", name, 100)]).length;
  assert.deepEqual(["perf_resources.tree_footprint_mb", "perf_hang.main_hang_ms", "perf_pacing.pacing_fps"].map(pair), [1, 1, 0]);
});

const fake = ({ signals = [], failing } = {}) => async (sql) => {
  if (sql.startsWith("SELECT AppVersion, uniqExact")) return [["0.2.53", "900"], ["0.2.52", "700"]];
  if (failing && sql.includes(failing)) throw new Error("ClickHouse: 500 busy\nmore");
  if (sql.includes("AS signal")) return signals;
  if (sql.includes("'app_freeze'")) return [["0.2.53", "macOS", "window_server", "ipc", "40", 80]];
  if (sql.includes("Event = 'perf_memory'")) return [["0.2.53", "macOS", "total_mb", "900", 2000, 6000, 9000, null], ["0.2.52", "macOS", "total_mb", "700", 2000, 4000, 9000, null]];
  if (sql.includes("Event = 'perf_gpui'")) return [["0.2.53", "macOS", "stalls", "900", 0, 3, 9, 1.25], ["0.2.53", "Linux", "stalls", "12", 0, 1, 2, 0.5]];
  return [];
};

test("the report shows flags, tables, causes and a placeholder while no new field has arrived", async () => {
  const text = await perfReport({ now: NOW, query: fake() });
  assert.match(text, /\*\*0\.2\.53\*\* macOS: Total memory 4,000 → 6,000 MB \(\+50% on 0\.2\.52; 900 and 700 installs\)/);
  assert.match(text, /\| macOS \| 0\.2\.53 \| 900 \| 1\.3, p95 3 \| – \| window_server \(ipc\) 80% \|/);
  assert.match(text, /\| Linux \| 0\.2\.53 \| 12 \(few\) \|/);
  assert.match(text, /\| macOS \| 0\.2\.52 \| 700 \| 2,000 \/ 4,000 \/ 9,000 \|/);
  assert.match(text, /None sent yet/);
  assert.doesNotMatch(text, /undefined|NaN|null/);
});

test("new fields show up by themselves, numbers as percentiles and names as the most common one", async () => {
  const signals = [["0.2.53", "macOS", "perf_resources.tree_footprint_mb", "90", 100, 200, 300, null, "150"],
    ["0.2.53", "macOS", "app_freeze.culprit", "80", null, null, null, null, "session_save"]];
  const text = await perfReport({ now: NOW, query: fake({ signals }) });
  assert.match(text, /\| perf_resources\.tree_footprint_mb \| macOS \| 0\.2\.53 \| 90 \| 100 \/ 200 \/ 300 \|/);
  assert.match(text, /\| app_freeze\.culprit \| macOS \| 0\.2\.53 \| 80 \| session_save \|/);
  assert.doesNotMatch(text, /None sent yet/);
});

test("one failing query leaves the rest of the report and says what is missing", async () => {
  const text = await perfReport({ now: NOW, query: fake({ failing: "AS signal" }) });
  assert.match(text, /Total memory 4,000/);
  assert.match(text, /Couldn't fetch:\*\* new fields: ClickHouse: 500 busy$/);
  assert.doesNotMatch(text, /None sent yet/);
});

test("no active version reads as no data, not as all clear", async () => {
  const text = await perfReport({ now: NOW, query: async () => [] });
  assert.match(text, /No data to compare/);
  assert.doesNotMatch(text, /- None\n/);
});

test("--json carries the rows and the flags", async () => {
  const data = JSON.parse(await perfReport({ now: NOW, json: true, query: fake() }));
  assert.equal(data.since, NOW - 7 * 864e5);
  assert.deepEqual(data.regressions.map((r) => r.metric), ["total_mb"]);
});
