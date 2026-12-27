import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const root = new URL("../../../../", import.meta.url);
const nginx = readFileSync(new URL("infra/site/nginx.conf", root), "utf8");
const server = nginx.slice(nginx.indexOf("\nserver {"), nginx.indexOf("\n  location "));
const locations = [...nginx.matchAll(/\n  location ([^\n]*) \{\n(.*?)\n  \}/gs)].map(([, path, body]) => ({ path, body }));

test("every response carries the security headers", () => {
  for (const header of [
    'Strict-Transport-Security "max-age=31536000"',
    'X-Content-Type-Options "nosniff"',
    'Referrer-Policy "strict-origin-when-cross-origin"',
    `Content-Security-Policy "frame-ancestors 'self'"`,
  ]) assert.ok(server.includes(`  add_header ${header} always;\n`), header);
});

test("a location's own headers never drop the security headers", () => {
  assert.match(server, /\n  add_header_inherit merge;\n/);
  assert.doesNotMatch(nginx, /add_header_inherit (?!merge)/);
});

test("an upstream's copy of a security header is hidden, even where a location hides others of its own", () => {
  const headers = ["Strict-Transport-Security", "X-Content-Type-Options", "Referrer-Policy"];
  for (const header of headers) assert.ok(server.includes(`\n  proxy_hide_header ${header};\n`), header);
  const own = locations.filter(({ body }) => /^    proxy_hide_header /m.test(body) && !/^    internal;$/m.test(body));
  assert.ok(own.length >= 5);
  for (const { path, body } of own) {
    for (const header of headers) assert.ok(body.includes(`\n    proxy_hide_header ${header};\n`), `${path}: ${header}`);
  }
});
