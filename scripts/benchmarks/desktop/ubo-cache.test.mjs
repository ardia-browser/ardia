import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { STORED_KEYS, engineSaved, storeBytes, uboStoreDir, UBO_ENGINE_KEY_SETS, UBO_ENGINE_KEYS, UBO_ID, UBO_SNAPSHOT_KEYS } from "./ubo-cache.mjs";

test("the engine counts as saved only when all three selfies are in both storage.local and uBO's IndexedDB", () => {
  assert.equal(engineSaved(), false);
  assert.equal(engineSaved({ local: ["compiledMagic", "selfieMagic"], indexedDB: [] }), false);
  assert.equal(engineSaved({ local: UBO_ENGINE_KEYS.slice(0, 2), indexedDB: UBO_ENGINE_KEYS }), false);
  assert.equal(engineSaved({ local: UBO_ENGINE_KEYS, indexedDB: [] }), false);
  assert.equal(engineSaved({ local: UBO_ENGINE_KEYS, indexedDB: UBO_ENGINE_KEYS.slice(1) }), false);
  assert.equal(engineSaved({ local: [...UBO_ENGINE_KEYS, "selfieMagic"], indexedDB: UBO_ENGINE_KEYS }), true);
});

test("Ardia's uBO saves its engine under its own selfie names (ubo.sh renames them), and those count too, but never a mix", () => {
  const [stock, ardia] = UBO_ENGINE_KEY_SETS;
  assert.deepEqual(ardia, ["cache/selfie/staticArdia2Main", "cache/selfie/staticArdia2NetFilteringEngine", "cache/selfie/staticArdia2ExtFilteringEngine"]);
  assert.equal(engineSaved({ local: ardia, indexedDB: ardia }), true);
  assert.equal(engineSaved({ local: ardia, indexedDB: stock }), false);
  assert.equal(engineSaved({ local: [ardia[0], ...stock.slice(1)], indexedDB: [ardia[0], ...stock.slice(1)] }), false);
});

const pointed = (suffix = "#1") => Object.fromEntries(UBO_SNAPSHOT_KEYS.map((key) => [key, `${key}${suffix}`]));

test("a pointer-only engine counts as saved only when every pointer names its own record in uBO's IndexedDB", () => {
  const [main, net] = UBO_SNAPSHOT_KEYS;
  const pointers = pointed();
  const records = Object.values(pointers);
  assert.deepEqual(UBO_SNAPSHOT_KEYS, ["cache/selfie/staticArdia3Main", "cache/selfie/staticArdia3NetFilteringEngine", "cache/selfie/staticArdia3ExtFilteringEngine"]);
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: records, pointers }), true);
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: UBO_SNAPSHOT_KEYS, pointers: {} }), false, "a full storage.local copy has no record");
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: Object.values(pointed("#2")), pointers }), false, "stale: the records are from another save");
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: records.slice(1), pointers }), false, "torn: one record is missing");
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: records, pointers: { ...pointers, [main]: undefined } }), false, "torn: one pointer is missing");
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: records, pointers: { ...pointers, [main]: pointers[net] } }), false, "mismatched: a pointer names another engine's record");
  assert.equal(engineSaved({ local: UBO_SNAPSHOT_KEYS, indexedDB: [...records, main], pointers: { ...pointers, [main]: main } }), false, "mismatched: a pointer without a record id");
  assert.equal(engineSaved({ local: UBO_ENGINE_KEYS, indexedDB: [...UBO_ENGINE_KEYS, ...records.slice(1)], pointers }), true, "a legacy engine still counts beside a torn one");
});

test("the store is uBO's own extension settings folder, and its size is the sum of its files", () => {
  const data = mkdtempSync(join(tmpdir(), "ubo-cache-"));
  try {
    const dir = uboStoreDir(data);
    assert.ok(dir.endsWith(join("Default", "Local Extension Settings", UBO_ID)));
    assert.equal(storeBytes(dir), 0);
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "000003.log"), "x".repeat(10));
    writeFileSync(join(dir, "000004.ldb"), "y".repeat(5));
    assert.equal(storeBytes(dir), 15);
  } finally {
    rmSync(data, { recursive: true, force: true });
  }
});

test("warm template validation enumerates keys without loading the compiled filter values", async () => {
  const request = (result) => {
    const r = { result };
    queueMicrotask(() => r.onsuccess());
    return r;
  };
  const pointers = pointed();
  const held = [...UBO_ENGINE_KEYS, ...Object.values(pointers).slice(1)];
  const store = { getKey: (key) => request(held.includes(key) ? key : undefined), get: () => assert.fail("read IndexedDB value") };
  const db = { objectStoreNames: { contains: () => true }, transaction: () => ({ objectStore: () => store }), close() {} };
  const indexedDB = { databases: async () => [{ name: "uBlock0CacheStorage" }], open: () => request(db) };
  const keys = (local) => runInNewContext(STORED_KEYS, { indexedDB, chrome: { storage: { local } } });
  const result = await keys({ getKeys: async () => ["other", ...UBO_ENGINE_KEYS], getBytesInUse: async () => 0, get: () => assert.fail("read storage values") });
  assert.deepEqual([...result.local], UBO_ENGINE_KEYS);
  assert.ok(engineSaved(result));
  assert.ok(engineSaved(await keys({ getBytesInUse: async () => 0, get: async (wanted) => {
    assert.deepEqual([...wanted], UBO_ENGINE_KEY_SETS.flat());
    return Object.fromEntries(UBO_ENGINE_KEYS.map((key) => [key, true]));
  } })));
  const [main, net, ext] = UBO_SNAPSHOT_KEYS;
  const snapshot = (sizes, values = pointers) => keys({
    getKeys: async () => [],
    getBytesInUse: async (key) => sizes[key] ?? 0,
    get: async (key) => (sizes[key] > 1024 ? assert.fail("read a full storage.local copy") : { [key]: values[key] }),
  });
  const torn = await snapshot({ [main]: 130, [net]: 130, [ext]: 9_000_000 });
  assert.deepEqual([...torn.local], UBO_SNAPSHOT_KEYS);
  assert.deepEqual({ ...torn.pointers }, { [main]: pointers[main], [net]: pointers[net] });
  assert.deepEqual([...torn.indexedDB], [...UBO_ENGINE_KEYS, pointers[net]]);
  assert.equal(engineSaved(torn), false);
  held.push(pointers[main]);
  assert.equal(engineSaved(await snapshot({ [main]: 130, [net]: 130, [ext]: 130 })), true);
  assert.equal(engineSaved(await snapshot({ [main]: 130, [net]: 130, [ext]: 130 }, { ...pointers, [ext]: { packed: true } })), false);
});
