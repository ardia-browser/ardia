import { test } from "node:test";
import assert from "node:assert/strict";

import { SseReader } from "../src/sse.ts";

test("one payload comes out per event", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push("data: one\n\ndata: two\n"), ["one"]);
  assert.deepEqual(reader.finish(), ["two"]);
});

test("a payload split over chunks arrives whole", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push("data: hel"), []);
  assert.deepEqual(reader.push("lo\n"), []);
  assert.deepEqual(reader.push("\n"), ["hello"]);
});

test("comments and fields that are not data are ignored", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push(": keepalive\nevent: message\nid: 7\ndata: text\n\n"), ["text"]);
});

test("several data lines make one payload", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push("data: a\ndata: b\n\n"), ["a\nb"]);
});

test("a carriage return stays out of the payload", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push("data: one\r\n\r\n"), ["one"]);
});

test("a stream that ends without a blank line still gives its last payload", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push("data: last\n"), []);
  assert.deepEqual(reader.finish(), ["last"]);
});

test("an empty stream gives nothing", () => {
  const reader = new SseReader();
  assert.deepEqual(reader.push(""), []);
  assert.deepEqual(reader.finish(), []);
});
