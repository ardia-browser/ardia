import assert from "node:assert/strict";
import { test } from "node:test";

import { SESSION_SECRET } from "../src/auth.ts";
import { Controller, DEFAULT_IDLE_MINUTES } from "../src/controller.ts";
import { FakeServer } from "./fakeServer.ts";
import { backend, clock, fromFetch, memoryClipboard, memorySecrets, memoryStorage } from "./helpers.ts";

const PASSWORD = "correct horse battery staple";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

test("Sync Now says why it can't sync a locked or signed-out vault", async () => {
  const server = new FakeServer();
  const time = clock();
  const controller = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: memorySecrets(),
    storage: memoryStorage(),
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: time.now,
  });
  await controller.start();
  await controller.configure("https://vault.test");

  const signedOutRequests = server.seen.length;
  await controller.sync();
  assert.equal(controller.error, "sign in first");
  assert.equal(server.seen.length, signedOutRequests);

  await controller.signUp("me@example.com", PASSWORD);
  await controller.sync();
  assert.equal(controller.error, null);

  controller.lock();
  const lockedRequests = server.seen.length;
  await controller.sync();
  assert.equal(controller.error, "unlock Cloud Vault first");
  assert.equal(server.seen.length, lockedRequests);

  await controller.unlock(PASSWORD);
  assert.equal(controller.error, null);

  time.advance((DEFAULT_IDLE_MINUTES + 1) * 60_000);
  const idleRequests = server.seen.length;
  await controller.sync();
  assert.equal(controller.phase, "locked");
  assert.equal(controller.vault?.vaultKey, null);
  assert.equal(controller.error, "unlock Cloud Vault first");
  assert.equal(server.seen.length, idleRequests);
});

test("Sync Now waits for startup session restore before reporting sign-in or lock state", async () => {
  const server = new FakeServer();
  const secrets = memorySecrets();
  const storage = memoryStorage();
  const first = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets,
    storage,
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });
  await first.start();
  await first.configure("https://vault.test");
  await first.signUp("me@example.com", PASSWORD);

  const secretGate = deferred<string | null>();
  let sessionReads = 0;
  const gatedSecrets = {
    get: async (key: string) => {
      if (key === SESSION_SECRET) {
        sessionReads++;
        return secretGate.promise;
      }
      return secrets.get(key);
    },
    set: secrets.set,
    remove: secrets.remove,
  };
  let settingsReads = 0;
  const countedStorage = {
    get: async (key: string) => {
      if (key === "settings") settingsReads++;
      return storage.get(key);
    },
    set: storage.set,
  };
  const restarted = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: gatedSecrets,
    storage: countedStorage,
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });

  const starting = restarted.start();
  const duplicateStart = restarted.start();
  assert.strictEqual(duplicateStart, starting);
  const requests = server.seen.length;
  const syncing = restarted.sync();
  secretGate.resolve(await secrets.get(SESSION_SECRET));
  await Promise.all([starting, duplicateStart, syncing]);

  assert.equal(settingsReads, 1);
  assert.equal(sessionReads, 1);
  assert.equal(restarted.phase, "locked");
  assert.equal(restarted.error, "unlock Cloud Vault first");
  assert.equal(server.seen.length, requests);

  const emptyGate = deferred<unknown>();
  const emptyStorage = memoryStorage();
  const gatedEmptyStorage = {
    get: async (key: string) => emptyGate.promise.then(() => emptyStorage.get(key)),
    set: emptyStorage.set,
  };
  const signedOut = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: memorySecrets(),
    storage: gatedEmptyStorage,
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });

  const startingEmpty = signedOut.start();
  const syncingEmpty = signedOut.sync();
  emptyGate.resolve(undefined);
  await Promise.all([startingEmpty, syncingEmpty]);

  assert.equal(signedOut.phase, "signedOut");
  assert.equal(signedOut.error, "sign in first");

  const keylessSecrets = memorySecrets();
  await keylessSecrets.set(SESSION_SECRET, JSON.stringify({ server: "https://vault.test", token: "tok", userId: "u1", email: "me@example.com" }));
  const keylessStorage = memoryStorage();
  await keylessStorage.set("settings", { server: "https://vault.test", idleMinutes: DEFAULT_IDLE_MINUTES, email: "me@example.com" });
  const keylessGate = deferred<unknown>();
  const gatedKeylessStorage = {
    get: async (key: string) => (key === "vault" ? keylessGate.promise.then(() => keylessStorage.get(key)) : keylessStorage.get(key)),
    set: keylessStorage.set,
  };
  const keyless = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: keylessSecrets,
    storage: gatedKeylessStorage,
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });

  const startingKeyless = keyless.start();
  const syncingKeyless = keyless.sync();
  keylessGate.resolve(null);
  await Promise.all([startingKeyless, syncingKeyless]);

  assert.equal(keyless.phase, "signedOut");
  assert.equal(keyless.error, "sign in first");
});

test("Sync Now reports a startup failure and recovers once start has settled", async () => {
  const server = new FakeServer();
  const gate = deferred<unknown>();
  const storage = memoryStorage();
  const failingStorage = {
    get: async () => gate.promise,
    set: storage.set,
  };
  const controller = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: memorySecrets(),
    storage: failingStorage,
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });

  const starting = controller.start();
  const syncing = controller.sync();
  gate.reject(new Error("storage unavailable"));
  await assert.rejects(starting, /storage unavailable/);
  await syncing;

  assert.equal(controller.error, "storage unavailable");

  await controller.sync();
  assert.equal(controller.error, "sign in first");
});
