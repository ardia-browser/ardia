import assert from "node:assert/strict";
import test, { type TestContext } from "node:test";
import type { ToolSet } from "ai";
import { z } from "zod";
import { createGitHubTools } from "./github.js";

const NUMBER = 99_999_999;
const UNAVAILABLE = { error: "Lookup unavailable. Use another source or try again later." };
const call = { toolCallId: "test", messages: [] };

function numberTools(): [string, ToolSet[string]][] {
  return Object.entries(createGitHubTools(async () => true))
    .filter(([, { inputSchema }]) => inputSchema instanceof z.ZodObject && "number" in inputSchema.shape);
}

function respond(t: TestContext, reply: (url: string) => Response) {
  t.mock.method(console, "error", () => {});
  t.mock.method(globalThis, "fetch", async (url: string) => reply(url));
}

test("every lookup by number names a number GitHub doesn't have", async (t) => {
  let status = 404;
  respond(t, () => new Response("{}", { status }));
  const tools = numberTools();
  assert.ok(tools.some(([name]) => name === "read_github"));
  for (const [name, { execute }] of tools) {
    for (status of [404, 410]) {
      assert.deepEqual(
        await execute!({ number: NUMBER }, call),
        { error: `Ardia has no issue or pull request #${NUMBER}.` },
        `${name} ${status}`,
      );
    }
    for (status of [403, 429, 500]) {
      assert.deepEqual(await execute!({ number: NUMBER }, call), UNAVAILABLE, `${name} ${status}`);
    }
  }
});

test("an issue stays readable when its comments are missing", async (t) => {
  const url = `https://github.com/ardia-browser/ardia/issues/${NUMBER}`;
  respond(t, (path) => path.includes("/comments")
    ? new Response("{}", { status: 404 })
    : Response.json({ number: NUMBER, title: "Split view", body: null, state: "open", html_url: url, updated_at: "2026-12-31T00:00:00Z", comments: 1 }));
  const result = await createGitHubTools().read_github!.execute!({ number: NUMBER }, call);
  assert.equal(result.url, url);
  assert.equal(result.comments, undefined);
});
