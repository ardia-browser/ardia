import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, test } from "node:test";
import { newestPair } from "./attention-signals.ts";
import { executiveInsights } from "./insights.ts";

const realFetch = globalThis.fetch;
const realWarn = console.warn;

function chReply(rows: unknown[][]) {
  return new Response(
    JSON.stringify({ meta: [], data: rows, statistics: { elapsed: 0.001, rows_read: rows.length, bytes_read: 8 } }),
    { status: 200, headers: { "Content-Type": "application/json" } },
  );
}

afterEach(() => {
  globalThis.fetch = realFetch;
  console.warn = realWarn;
});

test("executiveInsights ignores unshipped 0.3.0 local Cargo.toml dev builds as latest stable", async () => {
  process.env.CLICKHOUSE_URL = "http://clickhouse.test:8123/";
  process.env.CLICKHOUSE_USER = "dashboard";
  process.env.CLICKHOUSE_PASSWORD = "secret";
  console.warn = () => {};

  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(input instanceof Request ? input.url : String(input));
    if (url.hostname === "api.github.com" && url.pathname.includes("/git/matching-refs/tags/v")) {
      return Response.json([{ ref: "refs/tags/v0.2.53" }, { ref: "refs/tags/v0.2.52" }]);
    }
    if (url.hostname === "github.com") {
      return new Response("", { status: 404 });
    }
    const sql = String(init?.body ?? "");
    if (sql.includes("LogAttributes['previous_session']")) {
      return chReply([
        ["0.3.0", 2, 60, 20, 2, 60],
        ["0.2.53", 120, 400, 4, 4, 400],
        ["0.2.52", 100, 350, 3, 3, 350],
        ["", 222, 810, 27, 9, 810],
      ]);
    }
    return chReply([]);
  }) as typeof fetch;

  const result = await executiveInsights("7d");
  assert.equal(result.pulse.latestVersion, "0.2.53");
  assert.equal(result.pulse.prevStableVersion, "0.2.52");
  const stability = result.insights.find((card) => card.category === "Stability");
  assert.ok(stability);
  assert.equal(stability.id, "stability-0.2.53");
  assert.equal(stability.tone, "positive");
});

test("attention newestPair excludes unshipped local dev versions", () => {
  const rows = [
    { version: "0.3.0", nightly: false, launches: 60 },
    { version: "0.2.53", nightly: false, launches: 400 },
    { version: "0.2.52", nightly: false, launches: 350 },
  ];
  const pair = newestPair(rows, (r) => r.launches >= 30, ["0.2.53", "0.2.52"]);
  assert.equal(pair.newest?.version, "0.2.53");
  assert.equal(pair.previous?.version, "0.2.52");
});

test("dashboard server modules use shared release version helpers instead of inline 0.x regexes", () => {
  const root = join(import.meta.dirname, "..");
  const offenders: string[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith(".ts") && !entry.name.endsWith(".test.ts")) {
        if (/\/\^0\\\.\\d\+/.test(readFileSync(full, "utf8"))) offenders.push(full);
      }
    }
  };
  walk(root);
  assert.deepEqual(offenders, []);
});
