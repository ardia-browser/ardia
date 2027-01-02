import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { handleMcpRequest } from "./mcp-server.ts";

const realFetch = globalThis.fetch;
let queries = 0;

beforeEach(() => {
  process.env.CLICKHOUSE_URL = "http://clickhouse.test:8123/";
  process.env.CLICKHOUSE_USER = "dashboard";
  process.env.CLICKHOUSE_PASSWORD = "secret";
  queries = 0;
  globalThis.fetch = (async () => {
    queries++;
    return Response.json({ meta: [], data: [] });
  }) as typeof fetch;
});

afterEach(() => {
  globalThis.fetch = realFetch;
});

async function call(name: string, args: Record<string, unknown>) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } });
  const request = new Request("https://dash.ardia.dev/mcp", { method: "POST", headers: { "Content-Type": "application/json" }, body });
  const response = await handleMcpRequest(request, async () => ({ ok: true, email: "admin@ardia.dev", method: "token" }));
  return (await response.json()).result;
}

test("a tool refuses a choice it doesn't have instead of answering for another one", async () => {
  const wrong: [string, Record<string, unknown>, string][] = [
    ["clickhouse_correlate", { mode: "cohort" }, "mode"],
    ["clickhouse_correlate", { mode: "scatter", x: "memory", y: "freezes" }, "x"],
    ["clickhouse_correlate", { mode: "cohorts", outcome: "crashed" }, "outcome"],
    ["clickhouse_correlate", { mode: "timeseries", left: "visitors" }, "left"],
    ["clickhouse_correlate", { mode: "scatter", range: "14d" }, "range"],
    ["clickhouse_explain", { sql: "SELECT 1", mode: "estimate" }, "mode"],
    ["ardia_insights", { range: "14d" }, "range"],
  ];
  for (const [name, args, key] of wrong) {
    const result = await call(name, args);
    assert.equal(result.isError, true, `${name} ${key}`);
    assert.match(result.content[0].text, new RegExp(`^${key} must be one of: `));
  }
  assert.equal(queries, 0);
});

test("a choice left out or null keeps its default", async () => {
  const result = await call("clickhouse_explain", { sql: "SELECT 1", mode: null });
  assert.equal(result.isError, false);
  assert.equal(result.structuredContent.mode, "EXPLAIN indexes = 1");
});
