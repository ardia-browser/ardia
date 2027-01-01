import assert from "node:assert/strict";
import { test } from "node:test";
import { tweetSegments } from "./tweet-text.ts";

const linked = (text: string) => tweetSegments(text, null).filter((s) => s.kind !== "text").map((s) => s.text);

test("a number sign stays plain text", () => {
  const text = "my #1 browser of #2026";
  assert.deepEqual(tweetSegments(text, null), [{ kind: "text", text }]);
});

test("hashtags with a letter or underscore still link", () => {
  assert.deepEqual(linked("#browsers #2026goals #2026_ #ブラウザ"), ["#browsers", "#2026goals", "#2026_", "#ブラウザ"]);
});
