import { test } from "node:test";
import assert from "node:assert/strict";

import { hostOf, textOf } from "../src/page.ts";
import {
  appendAssistant,
  setAssistantText,
  turnsOf,
  withoutPendingReply,
} from "../src/conversation.ts";

test("the host comes out of an address", () => {
  assert.equal(hostOf("https://example.com/a?b=c"), "example.com");
  assert.equal(hostOf("http://www.example.com:8080/"), "www.example.com:8080");
  assert.equal(hostOf("about:blank"), "about:blank");
});

test("the page text keeps the words and drops the rest", () => {
  const snapshot = {
    refs: [
      { role: "heading", name: "A title" },
      { role: "button", name: "Sign in" },
      { role: "StaticText", name: "Some words" },
      { role: "paragraph", name: "Some words" },
      { role: "textbox", name: "Search", value: "typed" },
    ],
  };
  assert.equal(textOf(snapshot, 8000), "A title\nSome words");
});

test("a redacted row never reaches the model", () => {
  const snapshot = {
    refs: [
      { role: "StaticText", name: "safe" },
      { role: "StaticText", name: "secret", redacted: true },
    ],
  };
  assert.equal(textOf(snapshot, 8000), "safe");
});

test("the page text stops at its limit", () => {
  const refs = [];
  for (let index = 0; index < 100; index += 1) {
    refs.push({ role: "StaticText", name: `line ${index}` });
  }
  const text = textOf({ refs }, 40);
  assert.ok(text.length < 80, text);
  assert.match(text, /^line 0/);
});

test("a snapshot with no rows gives no text", () => {
  assert.equal(textOf({}, 8000), "");
  assert.equal(textOf(null, 8000), "");
});

test("an assistant answer grows instead of making a new bubble", () => {
  const messages = [{ role: "user" as const, text: "hi" }];
  const opened = appendAssistant(messages, "");
  const grown = appendAssistant(opened, "there");
  assert.equal(grown.length, 2);
  assert.equal(grown[1].text, "there");
});

test("the text of the open answer can be replaced", () => {
  const messages = [
    { role: "user" as const, text: "hi" },
    { role: "assistant" as const, text: "par" },
  ];
  const done = setAssistantText(messages, "partial");
  assert.equal(done[1].text, "partial");
  assert.equal(done.length, 2);
  assert.equal(setAssistantText(messages, "par"), messages);
});

test("a pending answer is dropped when the answer is stopped", () => {
  const messages = [
    { role: "user" as const, text: "hi" },
    { role: "assistant" as const, text: "" },
  ];
  assert.deepEqual(withoutPendingReply(messages), [messages[0]]);
  const answered = [{ role: "user" as const, text: "hi" }, { role: "assistant" as const, text: "yes" }];
  assert.deepEqual(withoutPendingReply(answered), answered);
});

test("only the turns that carry words go to the model", () => {
  const messages = [
    { role: "user" as const, text: "hi" },
    { role: "assistant" as const, text: "  " },
    { role: "assistant" as const, text: "hello" },
    { role: "assistant" as const, text: "broken", error: true },
  ];
  assert.deepEqual(turnsOf(messages), [
    { role: "user", text: "hi" },
    { role: "assistant", text: "hello" },
  ]);
});
