import assert from "node:assert/strict";
import test from "node:test";
import { captureProblems, defaultLists, patchStart, SEED_PATH, seedProblems, seedStorage, selfieKeys } from "./ubo-seed.mjs";

const START = "const x = 1;\n\nµb.isReadyPromise = (async function start() {\n    try {\n        await µb.restoreAdminSettings();\n    } catch (ex) {}\n})();\n";
const ASSETS = {
  "assets.json": { content: "internal" },
  "ublock-filters": { content: "filters" },
  easylist: { content: "filters" },
  "DEU-0": { content: "filters", off: true, lang: "de" },
  "public_suffix_list.dat": { content: "internal" },
};
const VERSION = "1.76.0b25";
const SELFIE_KEYS = ["Main", "NetFilteringEngine", "ExtFilteringEngine"].map((component) => `cache/selfie/staticArdia3${component}`);
const STORAGE_SOURCE = SELFIE_KEYS.map((key) => `io.toCache('${key.slice("cache/".length)}', {});`).join("\n");

function storage(overrides = {}) {
  const base = { version: VERSION, selectedFilterLists: ["user-filters", "ublock-filters", "easylist"], "cache/easylist": "raw", "cache/compiled/easylist": "compiled", "cache/assets.json": "{}", assetCacheRegistry: "registry", ardiaReloadPending: true };
  for (const key of SELFIE_KEYS) base[key] = `UOSC/lz4_1 ${key}`;
  return { ...base, ...overrides };
}

async function runLoader({ stored = {}, seed = { storage: storage() }, languages = ["en"], appVersion = VERSION, seedMissing = false } = {}) {
  const loader = patchStart(START).split("µb.isReadyPromise")[0];
  const writes = [];
  const fetched = [];
  const vAPI = { T0: 0, app: { version: appVersion }, storage: { get: async () => stored, set: async (bin) => void writes.push(["storage.local", bin]) } };
  const cacheStorage = { set: async (bin) => void writes.push(["cacheStorage", bin]) };
  const s14e = { isSerialized: (value) => typeof value === "string" && value.startsWith("UOSC"), deserializeAsync: async (value) => (value.endsWith("broken") ? undefined : { from: value }) };
  const importModule = async (path) => (path === "./s14e-serializer.js" ? s14e : undefined);
  const µb = { listMatchesEnvironment: (list) => typeof list.lang === "string" && list.lang.split(/\s+/).some((lang) => languages.includes(lang)) };
  const fetch = async (path) => {
    fetched.push(path);
    if (path === `/${SEED_PATH}`) {
      if (seedMissing) throw new TypeError("Failed to fetch");
      return { ok: true, json: async () => seed };
    }
    if (path === "/assets/assets.json") return { ok: true, json: async () => ASSETS };
    throw new Error(`unexpected fetch ${path}`);
  };
  const run = new Function("vAPI", "µb", "fetch", "ubolog", "cacheStorage", "importModule", `${loader.replace("import(", "importModule(")}\nreturn ardiaSeedFromPackage();`);
  await run(vAPI, µb, fetch, () => {}, cacheStorage, importModule);
  return { writes, fetched };
}

test("patching start.js loads the seed before uBlock Origin's own start sequence", () => {
  const patched = patchStart(START);
  assert.match(patched, /const ardiaSeedFromPackage = async/);
  assert.ok(patched.indexOf("await ardiaSeedFromPackage();") < patched.indexOf("await µb.restoreAdminSettings();"));
  assert.throws(() => patchStart(patched), /already loads a package seed/);
  assert.throws(() => patchStart("const x = 1;"), /no longer has exactly one start sequence/);
});

test("an empty profile in an English locale takes the seed, its engine snapshots through the cache storage first", async () => {
  const { writes } = await runLoader();
  assert.deepEqual(writes.map(([where]) => where), ["cacheStorage", "storage.local"]);
  assert.deepEqual(writes[0][1], Object.fromEntries(SELFIE_KEYS.map((key) => [key, { from: `UOSC/lz4_1 ${key}` }])));
  assert.deepEqual(writes[1][1], Object.fromEntries(Object.entries(storage()).filter(([key]) => !SELFIE_KEYS.includes(key))));
  const legacy = Object.fromEntries(Object.entries(storage()).map(([key, value]) => [key.replace("Ardia3", "Ardia2"), value]));
  assert.deepEqual((await runLoader({ seed: { storage: { ...legacy } } })).writes, [["storage.local", legacy]]);
});

test("a profile uBlock Origin already started in keeps its own storage", async () => {
  const { writes, fetched } = await runLoader({ stored: { version: "1.75.0b22" } });
  assert.deepEqual(writes, []);
  assert.deepEqual(fetched, []);
});

test("a locale that selects a regional list the seed lacks compiles its own lists", async () => {
  assert.deepEqual((await runLoader({ languages: ["de", "en"] })).writes, []);
  const withGerman = storage({ selectedFilterLists: ["user-filters", "ublock-filters", "easylist", "DEU-0"] });
  assert.deepEqual((await runLoader({ languages: ["de"], seed: { storage: withGerman } })).writes.map(([where]) => where), ["cacheStorage", "storage.local"]);
});

test("a seed from another uBlock Origin build, a malformed seed or no seed is ignored", async () => {
  assert.deepEqual((await runLoader({ appVersion: "1.77.0b26" })).writes, []);
  assert.deepEqual((await runLoader({ seed: { storage: storage({ selectedFilterLists: "all" }) } })).writes, []);
  assert.deepEqual((await runLoader({ seed: [] })).writes, []);
  assert.deepEqual((await runLoader({ seedMissing: true })).writes, []);
  const [main, net, ext] = SELFIE_KEYS;
  const incomplete = storage();
  delete incomplete[ext];
  for (const broken of [incomplete, storage({ [main]: `${main}#7f0c` }), storage({ [net]: "UOSC_1 broken" }), storage({ [ext]: { from: "raw" } })]) {
    assert.deepEqual((await runLoader({ seed: { storage: broken } })).writes, []);
  }
});

test("the default selection is user filters and every list not off by default", () => {
  assert.deepEqual(defaultLists(ASSETS), ["user-filters", "ublock-filters", "easylist"]);
});

test("the seed discovers the bundled snapshot keys and requires one key per component", () => {
  assert.deepEqual(selfieKeys(STORAGE_SOURCE), SELFIE_KEYS);
  assert.deepEqual(selfieKeys(STORAGE_SOURCE.replaceAll("Ardia3", "")), SELFIE_KEYS.map((key) => key.replace("Ardia3", "")));
  assert.throws(() => selfieKeys(STORAGE_SOURCE.replace("ExtFilteringEngine", "Other")), /exactly one selfie key for ExtFilteringEngine/);
  assert.throws(() => selfieKeys(STORAGE_SOURCE.repeat(2)), /exactly one selfie key for Main/);
});

test("a seed must hold a saved engine and exactly the default lists", () => {
  const validate = (input) => seedProblems(input, ASSETS, SELFIE_KEYS);
  assert.deepEqual(validate(storage()), []);
  assert.deepEqual(validate(storage({ [SELFIE_KEYS[1]]: "" })), [`no ${SELFIE_KEYS[1]}`]);
  assert.deepEqual(validate(storage({ selectedFilterLists: ["user-filters", "ublock-filters", "easylist", "DEU-0"] })), ["selects lists beyond the defaults: DEU-0"]);
  assert.deepEqual(validate(storage({ selectedFilterLists: ["user-filters", "easylist"] })), ["misses default lists: ublock-filters"]);
  assert.deepEqual(validate({}), ["no version", ...SELFIE_KEYS.map((key) => `no ${key}`), "no selectedFilterLists"]);
  const [main, net, ext] = SELFIE_KEYS;
  assert.deepEqual(validate(storage({ [main]: `${main}#7f0c`, [net]: `${main}#7f0c`, [ext]: "UOSC_1 " })), [`a pointer without its record in ${main}`, `another snapshot's pointer in ${net}`, `no serialized snapshot in ${ext}`]);
  const legacy = SELFIE_KEYS.map((key) => key.replace("Ardia3", "Ardia2"));
  assert.deepEqual(seedProblems(storage(Object.fromEntries(legacy.map((key) => [key, "UOSC_1 {}"]))), ASSETS, legacy), []);
});

test("a capture must read every snapshot back from an unchanged store", () => {
  const [main, net, ext] = SELFIE_KEYS;
  const registry = SELFIE_KEYS.map((key) => key.slice("cache/".length));
  const snapshots = Object.fromEntries(SELFIE_KEYS.map((key) => [key, "UOSC_1 {}"]));
  const local = { [main]: `${main}#7f0c`, [net]: `${net}#11aa`, [ext]: "UOSC_1 {}" };
  assert.deepEqual(captureProblems({ registry, local, snapshots, settled: true }, SELFIE_KEYS), []);
  assert.deepEqual(captureProblems({ registry: registry.slice(1), local, snapshots, settled: true }, SELFIE_KEYS), ["uBlock Origin has not registered every snapshot"]);
  assert.deepEqual(captureProblems({ registry, local, snapshots, settled: false }, SELFIE_KEYS), ["uBlock Origin rewrote a snapshot during the capture"]);
  assert.deepEqual(captureProblems({ registry, local: { ...local, [net]: `${main}#7f0c` }, snapshots: {}, settled: true }, SELFIE_KEYS), [`a pointer without its record in ${main}`, `another snapshot's pointer in ${net}`, `an unreadable ${ext}`]);
});

test("the seed keeps the saved engine and drops list copies uBlock Origin can rebuild and the bridge's own keys", () => {
  const kept = seedStorage(storage(), ASSETS);
  for (const key of [...SELFIE_KEYS, "version", "selectedFilterLists", "cache/assets.json", "assetCacheRegistry"]) assert.ok(key in kept, key);
  for (const key of ["cache/easylist", "cache/compiled/easylist", "ardiaReloadPending"]) assert.ok(!(key in kept), key);
});
