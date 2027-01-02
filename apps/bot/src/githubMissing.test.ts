import assert from "node:assert/strict";
import test from "node:test";
import { createGitHubTools } from "./github.js";

test("reading a number GitHub doesn't have says so", async (t) => {
  t.mock.method(console, "error", () => {});
  let status = 404;
  t.mock.method(globalThis, "fetch", async () => new Response("{}", { status }));
  const read = () => createGitHubTools().read_github!.execute!({ number: 99_999_999 }, { toolCallId: "test", messages: [] });
  const missing = { error: "Ardia has no issue or pull request #99999999." };
  assert.deepEqual(await read(), missing);
  status = 410;
  assert.deepEqual(await read(), missing);
  status = 500;
  assert.deepEqual(await read(), { error: "Lookup unavailable. Use another source or try again later." });
});
