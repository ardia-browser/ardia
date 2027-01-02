import assert from "node:assert/strict";
import test, { type TestContext } from "node:test";
import { createGitHubTools } from "./github.js";

async function search(
  t: TestContext,
  total: number,
  { incompleteResults = false, returned = Math.min(total, 8) } = {},
) {
  const items = Array.from({ length: returned }, (_, index) => ({
    number: index + 1,
    title: "Split view",
    body: null,
    state: "open",
    html_url: `https://github.com/ardia-browser/ardia/issues/${index + 1}`,
    updated_at: "2026-12-31T00:00:00Z",
  }));
  t.mock.method(globalThis, "fetch", async () => Response.json({ total_count: total, incomplete_results: incompleteResults, items }));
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

test("GitHub search stays incomplete when GitHub flags incomplete_results", async (t) => {
  const partial = await search(t, 3, { incompleteResults: true });
  assert.equal(partial.results.length, 3);
  assert.equal(partial.incomplete, true);
});

test("GitHub search is incomplete when total_count exceeds a short page", async (t) => {
  const short = await search(t, 5, { returned: 2 });
  assert.equal(short.results.length, 2);
  assert.equal(short.incomplete, true);
});

test("GitHub search is complete when no issues match", async (t) => {
  const empty = await search(t, 0);
  assert.equal(empty.results.length, 0);
  assert.equal(empty.incomplete, false);
});
