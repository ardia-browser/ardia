import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const VENDOR_EXT = new URL("../vendor/ubo/ext/", import.meta.url);
const bundled = { skip: existsSync(VENDOR_EXT) ? false : "needs the uBlock Origin build from scripts/ubo.sh" };

function bundledUnbreak() {
  const storage = readFileSync(new URL("js/storage.js", VENDOR_EXT), "utf8");
  const code = /^const ardiaUnbreakFilters = [\s\S]*?^µb\.ardiaWithUnbreakFilters = .*$/m.exec(storage)?.[0];
  assert.ok(code, "the bundled storage.js defines the unbreak filters");
  assert.match(storage, /µb\.compileFilters = function\(rawText, details = \{\}\) \{\n(?:.*\n){0,4}\s+rawText = µb\.ardiaWithUnbreakFilters\(rawText, details\.assetKey\);/);
  const ctx = vm.createContext({ µb: {} });
  vm.runInContext(code, ctx);
  return ctx.µb.ardiaWithUnbreakFilters;
}

async function engineFor(text) {
  globalThis.self ??= globalThis;
  const sfp = await import(new URL("js/static-filtering-parser.js", VENDOR_EXT));
  const { default: snfe } = await import(new URL("js/static-net-filtering.js", VENDOR_EXT));
  const { CompiledListReader, CompiledListWriter } = await import(new URL("js/static-filtering-io.js", VENDOR_EXT));
  const { FilteringContext } = await import(new URL("js/filtering-context.js", VENDOR_EXT));
  snfe.reset();
  const writer = new CompiledListWriter();
  const parser = new sfp.AstFilterParser({ maxTokenLength: snfe.MAX_TOKEN_LENGTH });
  const compiler = snfe.createCompiler(parser);
  for (const line of sfp.utils.preparser.prune(text, ["chromium"]).split("\n")) {
    parser.parse(line);
    if (parser.isFilter() && parser.isNetworkFilter()) compiler.compile(parser, writer);
  }
  snfe.fromCompiled(new CompiledListReader(writer.toString()));
  snfe.freeze();
  return (url, type = "xmlhttprequest", page = "https://x.com/home") => {
    const fc = new FilteringContext();
    fc.setDocOriginFromURL(page);
    fc.setURL(url);
    fc.setType(type);
    return snfe.matchRequest(fc) === 1 ? "blocked" : "allowed";
  };
}

const easyprivacy = () => readFileSync(new URL("assets/thirdparties/easylist/easyprivacy.txt", VENDOR_EXT), "utf8");
const APP_CONTEXT = ["https://x.com/i/api/1.1/graphql/app_context.json", "https://x.com/1.1/graphql/app_context.json"];

test("bundled EasyPrivacy blocks x.com's app_context.json on its own", bundled, async () => {
  const verdict = await engineFor(easyprivacy());
  for (const url of APP_CONTEXT) assert.equal(verdict(url), "blocked", url);
});

test("EasyPrivacy compiled by the bundled uBO lets x.com load app_context.json", bundled, async () => {
  const verdict = await engineFor(bundledUnbreak()(easyprivacy(), "easyprivacy"));
  for (const url of APP_CONTEXT) {
    assert.equal(verdict(url), "allowed", url);
    assert.equal(verdict(`${url}?variables=1`), "allowed", url);
  }
});

test("the x.com exception stays narrow", bundled, async () => {
  const verdict = await engineFor(bundledUnbreak()(easyprivacy(), "easyprivacy"));
  assert.equal(verdict("https://x.com/i/api/1.1/graphql/error_log.json"), "blocked");
  assert.equal(verdict("https://x.com/i/api/1.1/jot/client_event.json"), "blocked");
  assert.equal(verdict(APP_CONTEXT[0], "xmlhttprequest", "https://tracker.example/"), "blocked");
  assert.equal(verdict(APP_CONTEXT[0], "script"), "blocked");
});

test("the unbreak filters only join the list they unbreak", bundled, () => {
  const withUnbreak = bundledUnbreak();
  assert.equal(withUnbreak("||a.example^", "easylist"), "||a.example^");
  assert.equal(withUnbreak("||a.example^", "user-filters"), "||a.example^");
  assert.equal(withUnbreak(undefined, "easyprivacy"), undefined);
  assert.ok(withUnbreak("||a.example^", "easyprivacy").startsWith("||a.example^\n@@||x.com/"));
});
