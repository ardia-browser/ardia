import { test } from "node:test";
import assert from "node:assert/strict";

import { providerOf } from "../src/providers.ts";
import { chunk, end, start } from "../src/stream.ts";

function anthropic() {
  return start(providerOf("anthropic"));
}

function data(payload: unknown): string {
  return `data: ${JSON.stringify(payload)}\n\n`;
}

test("the text of a stream arrives as it arrives", () => {
  const run = anthropic();
  chunk(run, data({ type: "content_block_delta", delta: { type: "text_delta", text: "Hel" } }));
  assert.equal(run.text, "Hel");
  chunk(run, data({ type: "content_block_delta", delta: { type: "text_delta", text: "lo" } }));
  assert.equal(run.text, "Hello");
  const outcome = end(run, null);
  assert.deepEqual(outcome, { text: "Hello", error: false });
});

test("a stream that ends in the middle of a payload still gives its text", () => {
  const run = anthropic();
  chunk(run, "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}\n");
  assert.equal(run.text, "");
  const outcome = end(run, null);
  assert.deepEqual(outcome, { text: "Hi", error: false });
});

test("an error in the stream is what the user is told", () => {
  const run = anthropic();
  chunk(run, data({ type: "error", error: { message: "too long" } }));
  const outcome = end(run, null);
  assert.deepEqual(outcome, { text: "too long", error: true });
});

test("a refused request says what the server said", () => {
  const run = anthropic();
  run.status = 401;
  run.refused = true;
  chunk(run, JSON.stringify({ error: { message: "bad key" } }));
  const outcome = end(run, null);
  assert.deepEqual(outcome, { text: "bad key", error: true });
});

test("a refused request with nothing said still says the status", () => {
  const run = anthropic();
  run.status = 503;
  run.refused = true;
  const outcome = end(run, null);
  assert.deepEqual(outcome, { text: "The request failed with status 503.", error: true });
});

test("a request that was cut off says so", () => {
  const run = anthropic();
  const outcome = end(run, "the request was aborted");
  assert.deepEqual(outcome, { text: "the request was aborted", error: true });
});

test("an openai stream reads the same way", () => {
  const run = start(providerOf("openai"));
  chunk(run, data({ type: "response.output_text.delta", delta: "hi" }));
  assert.equal(run.text, "hi");
  assert.deepEqual(end(run, null), { text: "hi", error: false });
});

test("a local stream reads the same way", () => {
  const run = start(providerOf("local"));
  chunk(run, data({ choices: [{ delta: { content: "hi" } }] }));
  assert.equal(run.text, "hi");
  assert.deepEqual(end(run, null), { text: "hi", error: false });
});
