import assert from "node:assert/strict";
import { test } from "node:test";

import { newDraft } from "../src/editor.ts";
import { matchTier } from "../src/matching.ts";

test("a new login keeps the port of the page it was made on, so it fills there", () => {
  const page = "https://nas.example.com:5001/signin?next=home";
  const { url } = newDraft(page);
  assert.equal(url, "https://nas.example.com:5001");
  assert.equal(matchTier(url, page), "exact");
});

test("a new login starts from the site on https pages and empty elsewhere", () => {
  assert.equal(newDraft("https://github.com/login").url, "https://github.com");
  for (const url of ["http://github.com/login", "ardia://newtab", "", null, undefined]) assert.equal(newDraft(url).url, "");
});
