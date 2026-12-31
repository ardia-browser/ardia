import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { STORED_KEYS, engineSaved, storeBytes, uboStoreDir, waitForUboEngine, UBO_ENGINE_KEY_SETS, UBO_ENGINE_KEYS, UBO_ID } from "./ubo-cache.mjs";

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

test("warm template validation enumerates keys without loading the compiled filter values", async () => {
  const request = (result) => {
    const r = { result };
    queueMicrotask(() => r.onsuccess());
    return r;
  };
  const store = { getKey: (key) => request(UBO_ENGINE_KEYS.includes(key) ? key : undefined), get: () => assert.fail("read IndexedDB value") };
  const db = { objectStoreNames: { contains: () => true }, transaction: () => ({ objectStore: () => store }), close() {} };
  const indexedDB = { databases: async () => [{ name: "uBlock0CacheStorage" }], open: () => request(db) };
  const keys = (local) => runInNewContext(STORED_KEYS, { indexedDB, chrome: { storage: { local } } });
  const result = await keys({ getKeys: async () => ["other", ...UBO_ENGINE_KEYS], get: () => assert.fail("read storage values") });
  assert.deepEqual([...result.local], UBO_ENGINE_KEYS);
  assert.ok(engineSaved(result));
  assert.ok(engineSaved(await keys({ get: async (wanted) => {
    assert.deepEqual([...wanted], UBO_ENGINE_KEY_SETS.flat());
    return Object.fromEntries(UBO_ENGINE_KEYS.map((key) => [key, true]));
  } })));
});

test("an engine lost while the storage settles is waited for again, no read starts or counts after the time limit, and an interrupted wait ends at once", async (t) => {
  const whole = { local: UBO_ENGINE_KEYS, indexedDB: UBO_ENGINE_KEYS };
  const lost = { local: [], indexedDB: [] };
  const lateError = /didn't save its compiled engine/;
  let now = 0;
  let tick = 0;
  let replies = [];
  let reads = 0;
  t.mock.method(Date, "now", () => (now += tick));
  t.mock.method(globalThis, "fetch", async () => ({ json: async () => [{ url: `chrome-extension://${UBO_ID}/background.html`, webSocketDebuggerUrl: "ws://bench" }] }));
  const { WebSocket } = globalThis;
  t.after(() => { globalThis.WebSocket = WebSocket; });
  globalThis.WebSocket = class {
    constructor() { setImmediate(() => this.onopen()); }
    send() {
      const value = replies[reads++ % replies.length];
      now += 10;
      setImmediate(() => this.onmessage({ data: JSON.stringify({ result: { result: { value } } }) }));
    }
    close() {}
  };
  const wait = (answers, deadlineMs, options) => {
    replies = answers;
    reads = 0;
    return waitForUboEngine({ port: 1, dataDir: "/nowhere", deadlineMs, quietMs: 0, pollMs: 1, ...options });
  };
  assert.deepEqual((await wait([whole], 1000)).selfies, whole);
  assert.equal(reads, 2);
  for (const missing of [lost, null, { ...whole, indexedDB: [] }]) {
    assert.deepEqual((await wait([whole, missing, whole, whole], 1000)).selfies, whole);
    assert.equal(reads, 4);
    await assert.rejects(wait([whole, missing], 50), lateError);
    assert.equal(reads, 6);
  }
  await assert.rejects(wait([whole], 15), lateError);
  assert.equal(reads, 2);
  await assert.rejects(wait([whole], -1), lateError);
  assert.equal(reads, 0);
  tick = 1;
  const interrupted = async () => { throw new Error("interrupted"); };
  for (const [answer, quietMs] of [[lost, 0], [whole, 1000]]) {
    await assert.rejects(wait([answer], 1000, { quietMs, wait: interrupted }), /^Error: interrupted$/);
    assert.equal(reads, 1);
  }
});
