import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { RANGES } from "../lib/range.ts";
import { handleMcpRequest, MCP_TOOLS } from "./mcp-server.ts";

const realFetch = globalThis.fetch;
let savedEnv: Record<string, string | undefined> = {};
let queries = 0;

beforeEach(() => {
  savedEnv = {
    CLICKHOUSE_URL: process.env.CLICKHOUSE_URL,
    CLICKHOUSE_USER: process.env.CLICKHOUSE_USER,
    CLICKHOUSE_PASSWORD: process.env.CLICKHOUSE_PASSWORD,
  };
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
  for (const [key, value] of Object.entries(savedEnv)) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
});

async function rpc(method: string, params: Record<string, unknown> = {}) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params });
  const request = new Request("https://dash.ardia.dev/mcp", { method: "POST", headers: { "Content-Type": "application/json" }, body });
  const response = await handleMcpRequest(request, async () => ({ ok: true, email: "admin@ardia.dev", method: "token" }));
  return response.json();
}

async function call(name: string, args: Record<string, unknown>) {
  return (await rpc("tools/call", { name, arguments: args })).result;
}

function enumValues(toolName: string, key: string): readonly unknown[] {
  const tool = MCP_TOOLS.find((item) => item.name === toolName);
  assert.ok(tool, toolName);
  const spec = (tool.inputSchema.properties as Record<string, { enum?: readonly unknown[] }>)[key];
  assert.ok(spec?.enum, `${toolName}.${key}`);
  return spec.enum;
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

test("every remaining enum choice and cross-mode invalid choice fails closed with exact schema values", async () => {
  const wrong: [string, Record<string, unknown>, string][] = [
    ["clickhouse_correlate", { mode: "scatter", y: "latency" }, "y"],
    ["clickhouse_correlate", { mode: "scatter", segment: "region" }, "segment"],
    ["clickhouse_correlate", { mode: "timeseries", right: "signups" }, "right"],
    ["clickhouse_correlate", { mode: "cohorts", x: "bogus" }, "x"],
    ["clickhouse_correlate", { mode: "timeseries", outcome: "bogus" }, "outcome"],
    ["clickhouse_correlate", { mode: "scatter", left: "bogus" }, "left"],
  ];
  for (const [name, args, key] of wrong) {
    const result = await call(name, args);
    assert.equal(result.isError, true, `${name} ${key}`);
    assert.equal(result.content[0].text, `${key} must be one of: ${enumValues(name, key).join(", ")}`);
  }
  assert.equal(queries, 0);
});

test("empty strings, wrong case, surrounding whitespace, and non-string enum values are rejected", async () => {
  const wrong: [string, Record<string, unknown>, string][] = [
    ["clickhouse_correlate", { mode: "" }, "mode"],
    ["clickhouse_correlate", { mode: "scatter", range: "" }, "range"],
    ["clickhouse_explain", { sql: "SELECT 1", mode: "" }, "mode"],
    ["ardia_insights", { range: "" }, "range"],
    ["clickhouse_correlate", { mode: "SCATTER" }, "mode"],
    ["clickhouse_correlate", { mode: "scatter", range: "7D" }, "range"],
    ["clickhouse_explain", { sql: "SELECT 1", mode: "Plan" }, "mode"],
    ["clickhouse_correlate", { mode: "scatter", range: " 7d " }, "range"],
    ["clickhouse_correlate", { mode: "scatter", x: "Tabs" }, "x"],
    ["clickhouse_correlate", { mode: "scatter", range: 0 }, "range"],
    ["clickhouse_correlate", { mode: "scatter", range: 7 }, "range"],
    ["clickhouse_correlate", { mode: "scatter", range: false }, "range"],
    ["clickhouse_correlate", { mode: "scatter", range: true }, "range"],
    ["clickhouse_correlate", { mode: "scatter", range: {} }, "range"],
    ["clickhouse_correlate", { mode: "scatter", range: ["7d"] }, "range"],
    ["clickhouse_explain", { sql: "SELECT 1", mode: 0 }, "mode"],
    ["ardia_insights", { range: false }, "range"],
  ];
  for (const [name, args, key] of wrong) {
    const result = await call(name, args);
    assert.equal(result.isError, true, `${name} ${key} ${JSON.stringify(args)}`);
    assert.equal(result.content[0].text, `${key} must be one of: ${enumValues(name, key).join(", ")}`);
  }
  assert.equal(queries, 0);
});

test("missing or null required enum choice fails closed", async () => {
  const expected = `mode must be one of: ${enumValues("clickhouse_correlate", "mode").join(", ")}`;
  for (const args of [{}, { mode: null }, { outcome: "retained_2d" }]) {
    const result = await call("clickhouse_correlate", args);
    assert.equal(result.isError, true, JSON.stringify(args));
    assert.equal(result.content[0].text, expected);
  }
  const omitted = await rpc("tools/call", { name: "clickhouse_correlate" });
  assert.equal(omitted.result.isError, true);
  assert.equal(omitted.result.content[0].text, expected);
  assert.equal(queries, 0);
});

test("non-object arguments and non-string tool names return -32602 without running queries", async () => {
  for (const badArgs of [[], ["scatter"], "14d", 42, true]) {
    const reply = await rpc("tools/call", { name: "clickhouse_correlate", arguments: badArgs });
    assert.equal(reply.error?.code, -32602, JSON.stringify(badArgs));
    assert.equal(reply.error?.message, "arguments must be an object");
  }
  const badName = await rpc("tools/call", { name: ["ardia_insights"], arguments: {} });
  assert.equal(badName.error?.code, -32602);
  assert.match(badName.error?.message ?? "", /^Unknown tool:/);
  assert.equal(queries, 0);
});

test("valid enum choices and optional defaults run cleanly and tools/list shares RANGES", async () => {
  const listed = await rpc("tools/list");
  const tools = listed.result.tools as Array<{ name: string; inputSchema: { properties: Record<string, { enum?: unknown[] }> } }>;
  for (const name of ["clickhouse_correlate", "ardia_insights"]) {
    assert.deepEqual(tools.find((t) => t.name === name)?.inputSchema.properties.range?.enum, [...RANGES]);
  }

  for (const [args, expected] of [
    [{ sql: "SELECT 1" }, "EXPLAIN indexes = 1"],
    [{ sql: "SELECT 1", mode: null }, "EXPLAIN indexes = 1"],
    [{ sql: "SELECT 1", mode: "indexes" }, "EXPLAIN indexes = 1"],
    [{ sql: "SELECT 1", mode: "plan" }, "EXPLAIN"],
    [{ sql: "SELECT 1", mode: "pipeline" }, "EXPLAIN PIPELINE"],
  ] as const) {
    const res = await call("clickhouse_explain", { ...args });
    assert.equal(res.isError, false, JSON.stringify(args));
    assert.equal(res.structuredContent.mode, expected);
  }

  const scatter = await call("clickhouse_correlate", { mode: "scatter", range: null, x: null, y: null, segment: null });
  assert.equal(scatter.isError, false);
  assert.equal(scatter.structuredContent.range, "7d");
  assert.equal(scatter.structuredContent.x.id, "tabs");
  assert.equal(scatter.structuredContent.y.id, "total_mb");
  assert.equal(scatter.structuredContent.segment, "channel");

  const cohorts = await call("clickhouse_correlate", { mode: "cohorts", outcome: "had_crash", range: "30d" });
  assert.equal(cohorts.isError, false);
  assert.equal(cohorts.structuredContent.range, "30d");
  assert.equal(cohorts.structuredContent.outcome.id, "had_crash");

  const ts = await call("clickhouse_correlate", { mode: "timeseries", left: "dau", right: "freezes", range: "all" });
  assert.equal(ts.isError, false);
  assert.equal(ts.structuredContent.range, "all");
  assert.equal(ts.structuredContent.left.id, "dau");
  assert.equal(ts.structuredContent.right.id, "freezes");

  for (const args of [{}, { range: null }, { range: "all" }]) {
    const insights = await call("ardia_insights", args);
    assert.equal(insights.isError, false, JSON.stringify(args));
    assert.equal(insights.structuredContent.range, args.range === "all" ? "all" : "7d");
  }
});
