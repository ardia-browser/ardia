import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { STORED_KEYS, engineSaved, storeBytes, uboStoreDir, waitForUboEngine, UBO_ENGINE_KEY_SETS, UBO_ENGINE_KEYS, UBO_ID, UBO_SNAPSHOT_KEYS, UBO_SNAPSHOT_POINTER } from "./ubo-cache.mjs";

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

const storedKeys = (local, records) => {
  const request = (result) => {
    const r = { result };
    queueMicrotask(() => r.onsuccess());
    return r;
  };
  const store = {
    getKey: (key) => request(key in records ? key : undefined),
    get: (key) => (UBO_SNAPSHOT_KEYS.includes(key) ? request(records[key]) : assert.fail(`read the IndexedDB value of ${key}`)),
  };
  const db = { objectStoreNames: { contains: () => true }, transaction: () => ({ objectStore: () => store }), close() {} };
  const indexedDB = { databases: async () => [{ name: "uBlock0CacheStorage" }], open: () => request(db) };
  return runInNewContext(STORED_KEYS, { indexedDB, chrome: { storage: { local } } });
};

test("warm template validation enumerates keys without loading the compiled filter values", async () => {
  const records = Object.fromEntries(UBO_ENGINE_KEYS.map((key) => [key, {}]));
  const pointerOnly = async (wanted) => (wanted === UBO_SNAPSHOT_POINTER ? {} : assert.fail("read storage values"));
  const result = await storedKeys({ getKeys: async () => ["other", ...UBO_ENGINE_KEYS], get: pointerOnly }, records);
  assert.deepEqual([...result.local], UBO_ENGINE_KEYS);
  assert.ok(engineSaved(result));
  assert.ok(engineSaved(await storedKeys({ get: async (wanted) => {
    if (wanted === UBO_SNAPSHOT_POINTER) return {};
    assert.deepEqual([...wanted], [...UBO_ENGINE_KEY_SETS.flat(), ...UBO_SNAPSHOT_KEYS]);
    return Object.fromEntries(UBO_ENGINE_KEYS.map((key) => [key, true]));
  } }, records)));
});

test("a snapshot stored once counts as saved only when the browser would load it: its pointer names the generation of all three parts", async () => {
  const saved = async (pointer, generations, { local = [], older = [] } = {}) => {
    const records = Object.fromEntries(generations.map((generation, i) => [UBO_SNAPSHOT_KEYS[i], { key: UBO_SNAPSHOT_KEYS[i], value: { generation, part: {} } }]));
    for (const key of older) records[key] = {};
    return engineSaved(await storedKeys({ getKeys: async () => ["other", ...local], get: async () => (pointer === undefined ? {} : { [UBO_SNAPSHOT_POINTER]: pointer }) }, records));
  };
  assert.equal(await saved("g2", ["g2", "g2", "g2"]), true);
  assert.equal(await saved("g2", ["g2", "g1", "g2"]), false);
  assert.equal(await saved("g2", ["g1", "g1", "g1"]), false);
  assert.equal(await saved("g2", ["g2", "g2"]), false);
  assert.equal(await saved("g2", []), false);
  assert.equal(await saved(undefined, ["g2", "g2", "g2"]), false);
  assert.equal(await saved(undefined, [undefined, undefined, undefined]), false);

  const current = ["g2", "g2", "g2"];
  assert.equal(await saved("g2", current, { local: UBO_SNAPSHOT_KEYS }), false);
  assert.equal(await saved("g2", current, { local: UBO_SNAPSHOT_KEYS.slice(2) }), false);
  for (const older of UBO_ENGINE_KEY_SETS) {
    assert.equal(await saved("g2", current, { local: older }), false);
    assert.equal(await saved("g2", current, { older }), false);
    assert.equal(await saved("g2", current, { local: older, older }), false);
  }
});

test("a snapshot lost while the storage settles is waited for again, and never certified from the earlier read", async (t) => {
  const whole = { local: [], indexedDB: [], pointer: "b", generations: ["b", "b", "b"] };
  const lost = { local: [], indexedDB: [], generations: [null, null, null] };
  let left = [];
  t.mock.method(globalThis, "fetch", async () => ({ json: async () => [{ url: `chrome-extension://${UBO_ID}/background.html`, webSocketDebuggerUrl: "ws://bench" }] }));
  const { WebSocket } = globalThis;
  t.after(() => { globalThis.WebSocket = WebSocket; });
  globalThis.WebSocket = class {
    constructor() { setImmediate(() => this.onopen()); }
    send() {
      const value = left.length > 1 ? left.shift() : left[0];
      setImmediate(() => this.onmessage({ data: JSON.stringify({ result: { result: { value } } }) }));
    }
    close() {}
  };
  const wait = (replies, deadlineMs) => {
    left = [...replies];
    return waitForUboEngine({ port: 1, dataDir: "/nowhere", deadlineMs, quietMs: 0, pollMs: 1 });
  };
  assert.deepEqual((await wait([whole], 5000)).selfies, whole);
  const older = { ...whole, pointer: "a", generations: ["a", "a", "a"] };
  const again = await wait([older, lost, null, { ...whole, generations: ["b"] }, whole], 5000);
  assert.deepEqual([again.selfies, left.length], [whole, 1]);
  await assert.rejects(wait([whole, lost], 50), /didn't save its compiled engine/);
});
