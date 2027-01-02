import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { requestRecheck } from "./replies.ts";

const realFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = realFetch;
});

test("a recheck names the replies that are gone in a full sentence", async () => {
  process.env.TRIAGE_CLICKHOUSE_URL = "http://clickhouse.test:8123/";
  process.env.TRIAGE_CLICKHOUSE_PASSWORD = "secret";
  globalThis.fetch = (async () => Response.json({ data: [{ id: 7 }] })) as typeof fetch;

  await assert.rejects(requestRecheck([7, 12], "a@example.com"), { message: "Reply 12 doesn't exist" });
  await assert.rejects(requestRecheck([7, 12, 13], "a@example.com"), { message: "Replies 12, 13 don't exist" });
});
