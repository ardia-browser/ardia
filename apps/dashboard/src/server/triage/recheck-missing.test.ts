import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { requestRecheck } from "./replies.ts";

const ENV_KEYS = [
  "TRIAGE_CLICKHOUSE_URL",
  "TRIAGE_CLICKHOUSE_PASSWORD",
  "TRIAGE_CLICKHOUSE_USER",
  "TRIAGE_CLICKHOUSE_DATABASE",
] as const;

const realFetch = globalThis.fetch;
const savedEnv = new Map<string, string | undefined>();

beforeEach(() => {
  savedEnv.clear();
  for (const key of ENV_KEYS) savedEnv.set(key, process.env[key]);
  process.env.TRIAGE_CLICKHOUSE_URL = "http://clickhouse.test:8123/";
  process.env.TRIAGE_CLICKHOUSE_PASSWORD = "secret";
  delete process.env.TRIAGE_CLICKHOUSE_USER;
  delete process.env.TRIAGE_CLICKHOUSE_DATABASE;
});

afterEach(() => {
  globalThis.fetch = realFetch;
  for (const [key, value] of savedEnv) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
});

test("a recheck names the replies that are gone in a full sentence", async () => {
  const queries: string[] = [];
  globalThis.fetch = (async (_input: string | URL | Request, init?: RequestInit) => {
    queries.push(String(init?.body ?? ""));
    return Response.json({ data: [{ id: 7 }] });
  }) as typeof fetch;

  await assert.rejects(requestRecheck([7, 12], "a@example.com"), { message: "Reply 12 doesn't exist" });
  await assert.rejects(requestRecheck([12], "a@example.com"), { message: "Reply 12 doesn't exist" });
  await assert.rejects(requestRecheck([12, 12], "a@example.com"), { message: "Reply 12 doesn't exist" });
  await assert.rejects(requestRecheck([7, 12, 13], "a@example.com"), { message: "Replies 12, 13 don't exist" });
  assert.equal(queries.some((sql) => /\bINSERT\s+INTO\b/i.test(sql)), false);
});
