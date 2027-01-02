import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const SERVER = "apps/site/server";
const throwingParse = /\bnew\s+(?:globalThis\.)?URL\s*\((?:[^);]|\([^()]*\))*?\b(?:req|request)\b\??\.(?:url|originalUrl)\b/g;
const found = (code) => [...code.matchAll(throwingParse)].map(([call]) => call);

test("the site server never parses a request target with a constructor that throws", () => {
  const sources = files(SERVER, (path) => /\.[cm]?[jt]s$/.test(path) && !path.startsWith(`${SERVER}/test/`));
  assert.ok(sources.includes(`${SERVER}/lib/service.mjs`), "the request handler is scanned");
  const calls = sources.flatMap((path) => found(read(path)).map((call) => `${path}: ${call}`));
  assert.deepEqual(calls, [], "use URL.parse(req.url, base) and answer 400 when it is null");
});

test("the request target rule sees each way to write the throwing call and allows URL.parse", () => {
  for (const code of [
    'new URL(req.url, "http://feedback").pathname',
    'new URL (req.url, "http://feedback").pathname',
    'new URL\n(req.url, "http://feedback").pathname',
    'new URL(request.url)',
    'new URL(\n  req.url ?? "/",\n  base,\n)',
    'new URL(String(req.url), base)',
    'new URL(`http://feedback${req.url}`)',
    'new globalThis.URL(req?.originalUrl, base)',
  ]) assert.equal(found(code).length, 1, code);
  for (const code of [
    'URL.parse(req.url, "http://feedback")?.pathname',
    'new URL(donateReturnUrl).origin',
    'new URL("../../infra/", import.meta.url)',
    'new URL(base); handle(req.url)',
    'new URL(base).origin === req.url',
  ]) assert.deepEqual(found(code), [], code);
});
