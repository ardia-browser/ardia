import assert from "node:assert/strict";
import test, { type TestContext } from "node:test";
import { createGitHubTools } from "./github.js";

async function search(t: TestContext, total: number) {
  const items = Array.from({ length: Math.min(total, 8) }, (_, index) => ({
    number: index + 1,
    title: "Split view",
    body: null,
    state: "open",
    html_url: `https://github.com/ardia-browser/ardia/issues/${index + 1}`,
    updated_at: "2026-12-31T00:00:00Z",
  }));
  t.mock.method(globalThis, "fetch", async () => Response.json({ total_count: total, incomplete_results: false, items }));
  const { search_github } = createGitHubTools(async () => true);
  return await search_github!.execute!({ query: "split view" }, { toolCallId: "test", messages: [] }) as { results: unknown[]; incomplete: boolean };
}

test("GitHub search says when it found more than it returns", async (t) => {
  const more = await search(t, 9);
  assert.equal(more.results.length, 8);
  assert.equal(more.incomplete, true);
});

test("GitHub search is complete when every match is returned", async (t) => {
  const all = await search(t, 8);
  assert.equal(all.results.length, 8);
  assert.equal(all.incomplete, false);
});
