import { test } from "node:test";
import assert from "node:assert/strict";

import { hostOf, textOf } from "../src/page.ts";

test("the host of an address is what a person would say", () => {
  assert.equal(hostOf("https://example.com/a/b?c=d"), "example.com");
  assert.equal(hostOf("http://example.com:8080/"), "example.com:8080");
  assert.equal(hostOf("about:blank"), "about:blank");
  assert.equal(hostOf(""), "");
});

test("the page text keeps the words and drops the furniture", () => {
  const snapshot = {
    refs: [
      { ref: "e1", role: "RootWebArea", name: "Example" },
      { ref: "e2", role: "heading", name: "Welcome" },
      { ref: "e3", role: "StaticText", name: "Welcome" },
      { ref: "e4", role: "paragraph", name: "Body text" },
      { ref: "e5", role: "button", name: "Sign in" },
      { ref: "e6", role: "textbox", name: "Email" },
    ],
  };
  assert.equal(textOf(snapshot, 8000), "Welcome\nBody text");
});

test("a redacted field is left out", () => {
  const snapshot = {
    refs: [
      { ref: "e1", role: "StaticText", name: "Visible" },
      { ref: "e2", role: "StaticText", name: "Hidden", redacted: true },
    ],
  };
  assert.equal(textOf(snapshot, 8000), "Visible");
});

test("the page text stops at its budget", () => {
  const snapshot = {
    refs: [
      { ref: "e1", role: "StaticText", name: "aaaa" },
      { ref: "e2", role: "StaticText", name: "bbbb" },
      { ref: "e3", role: "StaticText", name: "cccc" },
    ],
  };
  assert.equal(textOf(snapshot, 10), "aaaa\nbbbb");
});

test("a snapshot that isn't a snapshot gives no text", () => {
  assert.equal(textOf(null, 8000), "");
  assert.equal(textOf({ refs: "no" }, 8000), "");
});
