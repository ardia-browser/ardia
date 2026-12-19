import { test } from "node:test";
import assert from "node:assert/strict";

import {
  build,
  contextBlock,
  endpointProblem,
  failureOf,
  modelNames,
  modelsUrl,
  parseEvent,
  providerOf,
  settingsFor,
} from "../src/providers.ts";

test("the anthropic request carries the key, the version and the turns", () => {
  const provider = providerOf("anthropic");
  const request = build(
    provider,
    provider.defaultEndpoint,
    "claude-test",
    "key",
    [{ role: "user", text: "hello" }],
    "",
  );
  const body = JSON.parse(request.body);
  assert.equal(request.headers["x-api-key"], "key");
  assert.equal(request.headers["anthropic-version"], "2023-06-01");
  assert.equal(body.model, "claude-test");
  assert.equal(body.stream, true);
  assert.deepEqual(body.messages, [{ role: "user", content: "hello" }]);
});

test("the openai request asks for the responses api and keeps nothing", () => {
  const provider = providerOf("openai");
  const request = build(
    provider,
    provider.defaultEndpoint,
    "gpt-test",
    "key",
    [{ role: "user", text: "hello" }],
    "the page",
  );
  const body = JSON.parse(request.body);
  assert.equal(request.headers.authorization, "Bearer key");
  assert.equal(body.store, false);
  assert.equal(body.stream, true);
  assert.deepEqual(body.input, [{ role: "user", content: "hello" }]);
  assert.match(body.instructions, /the page/);
});

test("a local request needs no key", () => {
  const provider = providerOf("local");
  const request = build(
    provider,
    provider.defaultEndpoint,
    "llama",
    "",
    [{ role: "user", text: "hello" }],
    "",
  );
  const body = JSON.parse(request.body);
  assert.equal(request.headers.authorization, undefined);
  assert.equal(body.messages[0].role, "system");
  assert.deepEqual(body.messages[1], { role: "user", content: "hello" });
});

test("the anthropic stream gives text, an end and an error", () => {
  const provider = providerOf("anthropic");
  assert.deepEqual(
    parseEvent(
      provider,
      JSON.stringify({ type: "content_block_delta", delta: { type: "text_delta", text: "hi" } }),
    ),
    { kind: "text", text: "hi" },
  );
  assert.deepEqual(parseEvent(provider, JSON.stringify({ type: "message_stop" })), {
    kind: "done",
  });
  assert.deepEqual(
    parseEvent(provider, JSON.stringify({ type: "error", error: { message: "no" } })),
    { kind: "error", text: "no" },
  );
  assert.equal(parseEvent(provider, JSON.stringify({ type: "ping" })), null);
});

test("the openai stream gives text, an end and an error", () => {
  const provider = providerOf("openai");
  assert.deepEqual(
    parseEvent(provider, JSON.stringify({ type: "response.output_text.delta", delta: "hi" })),
    { kind: "text", text: "hi" },
  );
  assert.deepEqual(parseEvent(provider, JSON.stringify({ type: "response.completed" })), {
    kind: "done",
  });
  assert.deepEqual(
    parseEvent(
      provider,
      JSON.stringify({ type: "response.failed", response: { error: { message: "no" } } }),
    ),
    { kind: "error", text: "no" },
  );
});

test("a local stream gives text and an end", () => {
  const provider = providerOf("local");
  assert.deepEqual(
    parseEvent(provider, JSON.stringify({ choices: [{ delta: { content: "hi" } }] })),
    { kind: "text", text: "hi" },
  );
  assert.deepEqual(
    parseEvent(provider, JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }] })),
    { kind: "done" },
  );
  assert.deepEqual(parseEvent(provider, JSON.stringify({ error: { message: "no" } })), {
    kind: "error",
 text: "no" },
  );
});

test("the end of a stream is told apart from text", () => {
  const provider = providerOf("openai");
  assert.deepEqual(parseEvent(provider, "[DONE]"), { kind: "done" });
  assert.equal(parseEvent(provider, "not json"), null);
});

test("the models address sits beside the chat address", () => {
  assert.equal(
    modelsUrl("https://api.anthropic.com/v1/messages"),
    "https://api.anthropic.com/v1/models",
  );
  assert.equal(
    modelsUrl("https://api.openai.com/v1/responses"),
    "https://api.openai.com/v1/models",
  );
  assert.equal(
    modelsUrl("http://127.0.0.1:11434/v1/chat/completions/"),
    "http://127.0.0.1:11434/v1/models",
  );
});

test("the model list comes back sorted and without repeats", () => {
  assert.deepEqual(
    modelNames(JSON.stringify({ data: [{ id: "b" }, { id: "a" }, { id: "b" }] })),
    ["a", "b"],
  );
  assert.deepEqual(modelNames("not json"), []);
  assert.deepEqual(modelNames(JSON.stringify({ data: "no" })), []);
});

test("a refusal says what the server said", () => {
  assert.equal(
    failureOf(401, JSON.stringify({ error: { message: "bad key" } })),
    "bad key",
  );
  assert.equal(failureOf(500, ""), "The request failed with status 500.");
  assert.equal(failureOf(500, "plain trouble"), "plain trouble");
});

test("the page context names the page and its text", () => {
  const block = contextBlock({ url: "https://example.com/a", title: "A", text: "body" });
  assert.match(block, /Title: A/);
  assert.match(block, /Address: https:\/\/example.com\/a/);
  assert.match(block, /Page text:\nbody/);
  assert.equal(contextBlock({ url: "", title: "", text: "" }), "");
});

test("switching a provider starts from its own defaults", () => {
  const saved = {
    provider: "anthropic" as const,
    endpoint: "https://api.anthropic.com/v1/messages",
    model: "claude-test",
  };
  const local = settingsFor("local", saved);
  assert.equal(local.provider, "local");
  assert.equal(local.endpoint, "http://127.0.0.1:11434/v1/chat/completions");
  assert.equal(local.model, "llama3.2");
  const same = settingsFor("anthropic", saved);
  assert.equal(same.model, "claude-test");
  assert.equal(same.endpoint, "https://api.anthropic.com/v1/messages");
});

test("an unknown provider falls back to the first one", () => {
  assert.equal(providerOf("nonsense").id, "anthropic");
  assert.equal(settingsFor("nonsense", null).provider, "anthropic");
});

test("a local server that names its failure is heard", () => {
  const provider = providerOf("local");
  const event = parseEvent(provider, JSON.stringify({ error: "model not found" }));
  assert.deepEqual(event, { kind: "error", text: "model not found" });
  assert.equal(
    failureOf(404, JSON.stringify({ error: "model not found" })),
    "model not found",
  );
});

test("an api key never travels over plain http to a remote host", () => {
  const provider = providerOf("anthropic");
  assert.equal(endpointProblem(provider, "https://api.anthropic.com/v1/messages", "key"), null);
  assert.equal(endpointProblem(provider, "http://api.anthropic.com/v1/messages", "key"), "An API key needs an https address.");
  assert.equal(endpointProblem(provider, "http://127.0.0.1:11434/v1/chat/completions", "key"), null);
  assert.equal(endpointProblem(provider, "http://localhost:11434/v1/chat/completions", "key"), null);
  assert.equal(endpointProblem(provider, "http://[::1]:11434/v1/chat/completions", "key"), null);
});

test("an address without a key may still be plain http", () => {
  const provider = providerOf("local");
  assert.equal(endpointProblem(provider, "http://192.168.1.10:11434/v1/chat/completions", ""), null);
});

test("an address has to be an http url", () => {
  const provider = providerOf("anthropic");
  assert.equal(endpointProblem(provider, "not an address", ""), "That address isn't a valid URL.");
  assert.equal(endpointProblem(provider, "ftp://example.com/v1/messages", ""), "The address has to use http or https.");
  assert.equal(endpointProblem(provider, "file:///etc/passwd", ""), "The address has to use http or https.");
});

test("an empty address falls back to the provider's own", () => {
  const provider = providerOf("openai");
  assert.equal(endpointProblem(provider, "  ", "key"), null);
});
