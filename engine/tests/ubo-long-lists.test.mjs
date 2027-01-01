import assert from "node:assert/strict";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import { OfflineError, patchedUblock } from "../../scripts/lib/ublock-pinned.mjs";

const UBO_SCRIPT = new URL("../../crates/app/resources/ubo.sh", import.meta.url);
const LIMIT = 2 ** 24;
const FILLER = 1_000;
const NEAR = 40;
const NO_LIMIT = { "const ARDIA_TRIE_LIMIT = 0x01000000;": "const ARDIA_TRIE_LIMIT = 0x02000000;" };
const FEW_WORDS = { "filterDataWritePtr + mostWords > ARDIA_TRIE_LIMIT": "filterDataWritePtr + mostWords > 0" };
const address = (rule) => `https://site.example${rule.split("$")[0]}`;
const nearRule = (i) => `/nearlimit/x_${String(i).padStart(4, "0")}${i % 2 ? "$domain=reader.example" : ""}`;
const fillers = (length) => Array.from({ length: Math.ceil(length / FILLER) }, (_, i) => {
  const size = Math.min(FILLER, length - i * FILLER);
  return `/filler${String(i).padStart(6, "0")}/`.padEnd(size, "z");
});

const built = [];
let offline;

before(async () => {
  try {
    for (const edits of [{}, NO_LIMIT, FEW_WORDS]) {
      const one = await patchedUblock(UBO_SCRIPT);
      built.push(one);
      const file = join(fileURLToPath(one.ext), "js/static-net-filtering.js");
      let source = readFileSync(file, "utf8");
      for (const [from, to] of Object.entries(edits)) {
        assert.equal(source.split(from).length, 2, from);
        source = source.replace(from, to);
      }
      writeFileSync(file, source);
    }
  } catch (error) {
    if (!(error instanceof OfflineError)) throw error;
    offline = error.message;
  }
});

after(() => built.forEach(({ remove }) => remove()));

async function open(which) {
  const load = (file) => import(pathToFileURL(join(fileURLToPath(built[which].ext), `js/${file}.js`)).href);
  globalThis.vAPI ??= { localStorage: { getItem: () => null, setItem() {}, removeItem() {} }, webextFlavor: { env: [] } };
  const { default: Trie } = await load("biditrie");
  const { default: engine } = await load("static-net-filtering");
  const { FilteringContext } = await load("filtering-context");
  const { CompiledListReader, CompiledListWriter } = await load("static-filtering-io");
  const { AstFilterParser } = await load("static-filtering-parser");
  const ends = new Map();
  const inTrie = [];
  const { storeString, add } = Trie.prototype;
  Trie.prototype.storeString = function (text) {
    const at = storeString.call(this, text);
    ends.set(text, at + text.length);
    return at;
  };
  Trie.prototype.add = function (root, at, length, pivot) {
    inTrie.push(at + length);
    return add.call(this, root, at, length, pivot);
  };
  const compile = (rules, everyLineIsARule) => {
    const writer = new CompiledListWriter();
    const parser = new AstFilterParser({ maxTokenLength: engine.MAX_TOKEN_LENGTH, trustedSource: true });
    const compiler = engine.createCompiler(parser);
    compiler.start(writer);
    for (const rule of rules) {
      parser.parse(rule);
      const compiled = parser.isNetworkFilter() && !parser.hasError() && compiler.compile(parser, writer);
      if (everyLineIsARule) assert.ok(compiled, rule.slice(0, 60));
    }
    compiler.finish(writer);
    parser.finish();
    return new CompiledListReader(writer.toString());
  };
  return {
    engine,
    ends,
    inTrie,
    load(...lists) {
      ends.clear();
      inTrie.length = 0;
      engine.reset();
      for (const list of lists) engine.fromCompiled(compile(list, true));
      engine.freeze();
    },
    loadPackaged(texts) {
      engine.reset();
      for (const text of texts) engine.fromCompiled(compile(text.split("\n"), false));
      engine.freeze();
    },
    lost(rules) {
      const context = new FilteringContext();
      return rules.filter((rule) => engine.matchRequest(context.fromDetails({ originURL: "https://reader.example/", url: address(rule), type: "script" })) !== 1);
    },
  };
}

const near = Array.from({ length: NEAR }, (_, i) => nearRule(i));
const textOf = (rule) => rule.split("$")[0];
const LENGTH = textOf(near[0]).length;
const upTo = (shift) => fillers(LIMIT - (NEAR / 2) * LENGTH + shift);

for (const shift of [-1, 0, 1, LENGTH >> 1]) {
  test(`rules around the 16 MB position all work, ${shift} bytes from its edge`, { timeout: 60_000 }, async (t) => {
    if (offline) return t.skip(offline);
    const { engine, ends, inTrie, load, lost } = await open(0);
    load(upTo(shift), near);
    const at = near.map((rule) => ends.get(textOf(rule)));
    assert.equal(at[NEAR / 2 - 1], LIMIT + shift, "the rule in the middle ends where it should");
    assert.deepEqual(lost(near), [], "as loaded");
    engine.optimize(0);
    assert.deepEqual(lost(near), [], "after the rules moved into the trie");
    assert.deepEqual(inTrie.toSorted((a, b) => a - b), at.filter((end) => end <= LIMIT), "exactly the rules that fit are in the trie");
    const saved = structuredClone(engine.toSelfie());
    assert.equal(engine.ardiaKeepsEveryRule(), true);
    assert.equal(engine.fromSelfie(saved), true);
    assert.deepEqual(lost(near), [], "from the saved engine");
  });
}

test("a list that arrives after 16 MB of other rules keeps all of its own", { timeout: 60_000 }, async (t) => {
  if (offline) return t.skip(offline);
  const { engine, inTrie, load, lost } = await open(0);
  load(fillers(LIMIT + FILLER - (LIMIT % FILLER)), near);
  engine.optimize(0);
  assert.deepEqual(lost(near), []);
  assert.deepEqual(inTrie, []);
});

test("without the limit the engine notices the lost rules, refuses its saved copy, and works without the trie", { timeout: 60_000 }, async (t) => {
  if (offline) return t.skip(offline);
  const { engine, load, lost } = await open(1);
  load(upTo(0), near);
  engine.optimize(0);
  assert.ok(lost(near).length > 0, "rules are lost");
  assert.equal(engine.ardiaKeepsEveryRule(), false);
  assert.equal(engine.fromSelfie(structuredClone(engine.toSelfie())), false);
  engine.ardiaStopUsingTrie();
  load(upTo(0), near);
  assert.equal(engine.ardiaKeepsEveryRule(), true);
  assert.deepEqual(lost(near), []);
  assert.equal(engine.fromSelfie(structuredClone(engine.toSelfie())), true);
  assert.deepEqual(lost(near), []);
});

test("a saved engine without its samples is refused", async (t) => {
  if (offline) return t.skip(offline);
  const { engine, load } = await open(0);
  load(near);
  const { ardiaTrieSamples, ...older } = structuredClone(engine.toSelfie());
  assert.ok(ardiaTrieSamples.length > 0);
  assert.equal(engine.fromSelfie(older), false);
});

test("an engine saved from the packaged lists, the way the app ships it, is accepted by a new blocker", { timeout: 60_000 }, async (t) => {
  if (offline) return t.skip(offline);
  const { engine, loadPackaged } = await open(0);
  const { serialize, deserialize } = await import(new URL("js/s14e-serializer.js", built[0].ext).href);
  const packaged = (path) => new URL(path, built[0].ext);
  const texts = Object.values(JSON.parse(readFileSync(packaged("assets/assets.json"), "utf8")))
    .filter(({ content, off }) => content === "filters" && !off)
    .map(({ contentURL }) => [contentURL].flat().find((path) => !path.startsWith("http") && existsSync(packaged(path))))
    .map((path) => readFileSync(packaged(path), "utf8"));
  loadPackaged(texts);
  const shipped = JSON.parse(JSON.stringify(serialize(engine.toSelfie(), { compress: true, compressThreshold: 0 })));
  engine.reset();
  const saved = deserialize(shipped);
  assert.ok(saved.ardiaTrieSamples.length > 500, `${saved.ardiaTrieSamples.length} samples`);
  assert.equal(engine.fromSelfie(saved), true);
  assert.ok(engine.acceptedCount > 200_000, `${engine.acceptedCount} rules`);
});

test("the check leaves no trace in the answer to the next request", async (t) => {
  if (offline) return t.skip(offline);
  const { engine, load, lost } = await open(0);
  load(near);
  engine.optimize(0);
  const one = near.slice(0, 1);
  assert.deepEqual(lost(one), []);
  assert.equal(engine.ardiaKeepsEveryRule(), true);
  assert.deepEqual(lost(one), []);
});

test("rules stay out of the trie when their conditions would get a position that doesn't fit", async (t) => {
  if (offline) return t.skip(offline);
  const { engine, inTrie, load, lost } = await open(2);
  load(near);
  engine.optimize(0);
  assert.deepEqual(inTrie, []);
  assert.deepEqual(lost(near), []);
});
