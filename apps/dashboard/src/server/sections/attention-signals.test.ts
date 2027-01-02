import assert from "node:assert/strict";
import { afterEach, mock, test } from "node:test";
import { attention } from "./attention-signals.ts";

const DAY = 86_400_000;
const realFetch = globalThis.fetch;
const realWarn = console.warn;

afterEach(() => {
  globalThis.fetch = realFetch;
  console.warn = realWarn;
  mock.timers.reset();
});

const dayBefore = (days: number) => new Date(Date.now() - days * DAY).toISOString().slice(0, 10);

const errorRow = (group: number, event: number) => [
  `${group}-${event}`, Date.now() - 3_600_000, "app", `person-${event}`, `Error${group}`, `Broken part ${group}`, "0.2.53", "", "", "", "macOS 27.2 · arm64", "error", "", "",
];

function serve({ now, uncleanPeople, earlierCohorts, lastGroupEvents, extraGroups }: { now: string; uncleanPeople: number; earlierCohorts: number; lastGroupEvents: number; extraGroups: number }) {
  mock.timers.enable({ apis: ["Date"], now: Date.parse(now) });
  process.env.CLICKHOUSE_URL = "http://clickhouse.test:8123/";
  process.env.CLICKHOUSE_USER = "dashboard";
  process.env.CLICKHOUSE_PASSWORD = "secret";
  console.warn = () => {};
  const rowsFor = (sql: string): unknown[][] => {
    if (sql.includes("LogAttributes['previous_session']")) return [["0.2.54-nightly.3", 5, 40, 8, uncleanPeople, 40], ["0.2.53", 120, 400, 4, 4, 400]];
    if (sql.includes("has(days, d0 + 1)")) {
      const earlier = Array.from({ length: earlierCohorts }, (_, i) => [dayBefore(4 + earlierCohorts - i), 30, 20, 0, 0, 20]);
      return [...earlier, [dayBefore(4), 30, 3, 0, 0, 3]];
    }
    if (sql.includes("SELECT Uuid, toUnixTimestamp64Milli(Timestamp)")) {
      const leading = [1, 2, 3].flatMap((group) => [1, 2, 3].map((event) => errorRow(group, event)));
      const rest = Array.from({ length: extraGroups }, (_, i) => Array.from({ length: lastGroupEvents }, (_, event) => errorRow(4 + i, event))).flat();
      return [...leading, ...rest];
    }
    return [];
  };
  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(input instanceof Request ? input.url : String(input));
    if (url.hostname !== "clickhouse.test") return new Response("", { status: 404 });
    const data = rowsFor(String(init?.body ?? ""));
    return Response.json({ meta: [], data, statistics: { elapsed: 0.001, rows_read: data.length, bytes_read: 8 } });
  }) as typeof fetch;
}

async function cards() {
  const { items } = await attention("7d");
  const find = (key: string) => {
    const item = items.find((i) => i.key === key);
    assert.ok(item, `${key} missing from ${items.map((i) => `${i.key}: ${i.value}`).join(", ")}`);
    return item;
  };
  return { unclean: find("unclean-0.2.54-nightly.3"), retention: find("retention"), more: find("error-more") };
}

test("Attention signals name one person, cohort, group and event in the singular (#20937)", async () => {
  serve({ now: "2026-12-20T12:00:00Z", uncleanPeople: 1, earlierCohorts: 1, lastGroupEvents: 1, extraGroups: 1 });
  const { unclean, retention, more } = await cards();
  assert.equal(unclean.value, "20.0% of 40 launches followed an unclean exit (1 person)");
  assert.equal(retention.comparison, "67% across the 1 cohort before");
  assert.equal(more.title, "1 more new error group");
  assert.equal(more.value, "1 event");
});

test("Attention signals keep the plural for larger counts (#20937)", async () => {
  serve({ now: "2026-12-27T12:00:00Z", uncleanPeople: 2, earlierCohorts: 2, lastGroupEvents: 2, extraGroups: 2 });
  const { unclean, retention, more } = await cards();
  assert.equal(unclean.value, "20.0% of 40 launches followed an unclean exit (2 people)");
  assert.equal(retention.comparison, "67% across the 2 cohorts before");
  assert.equal(more.title, "2 more new error groups");
  assert.equal(more.value, "4 events");
});
