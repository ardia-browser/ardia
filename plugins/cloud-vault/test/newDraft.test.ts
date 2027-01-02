import assert from "node:assert/strict";
import { test } from "node:test";

import { EMPTY_DRAFT, newDraft } from "../src/editor.ts";
import { matchTier } from "../src/matching.ts";

test("a new login keeps the port of the page it was made on, so it fills there", () => {
  const page = "https://nas.example.com:5001/signin?next=home";
  const draft = newDraft(page);
  assert.deepEqual(draft, { ...EMPTY_DRAFT, url: "https://nas.example.com:5001" });
  assert.equal(matchTier(draft.url, page), "exact");
  draft.title = "NAS";
  assert.equal(EMPTY_DRAFT.title, "");
});

test("a new login normalizes default port 443, scheme, host case and strips userinfo, path, query and fragment", () => {
  assert.equal(newDraft("https://github.com/login").url, "https://github.com");
  const defaultPort = "https://example.com:443/login";
  const defaultDraft = newDraft(defaultPort);
  assert.equal(defaultDraft.url, "https://example.com");
  assert.equal(matchTier(defaultDraft.url, defaultPort), "exact");
  assert.equal(matchTier(defaultDraft.url, "https://example.com/login"), "exact");
  const normalizedPage = "HTTPS://user:pass@Example.COM:8443/signin?next=1#top";
  const normalizedDraft = newDraft(normalizedPage);
  assert.equal(normalizedDraft.url, "https://example.com:8443");
  assert.equal(matchTier(normalizedDraft.url, normalizedPage), "exact");
});

test("a new login preserves bracketed IPv6 literals with and without ports", () => {
  const withPort = "https://[::1]:8443/signin";
  const withPortDraft = newDraft(withPort);
  assert.equal(withPortDraft.url, "https://[::1]:8443");
  assert.equal(matchTier(withPortDraft.url, withPort), "exact");
  const defaultPort = "https://[2001:DB8::1]:443/login";
  const defaultPortDraft = newDraft(defaultPort);
  assert.equal(defaultPortDraft.url, "https://[2001:db8::1]");
  assert.equal(matchTier(defaultPortDraft.url, defaultPort), "exact");
  const bare = "https://[2001:db8::1]/login";
  const bareDraft = newDraft(bare);
  assert.equal(bareDraft.url, "https://[2001:db8::1]");
  assert.equal(matchTier(bareDraft.url, bare), "exact");
});

test("a new login starts empty for non-https, internal, malformed and missing URLs", () => {
  for (const url of [
    "http://github.com/login",
    "http://localhost:3000/login",
    "http://[::1]:3000/login",
    "ardia://newtab",
    "https://",
    "https://nas.example.com:99999/signin",
    "",
    null,
    undefined,
  ]) {
    assert.equal(newDraft(url).url, "", String(url));
  }
});
