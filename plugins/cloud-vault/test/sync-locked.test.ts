import assert from "node:assert/strict";
import { test } from "node:test";

import { Controller } from "../src/controller.ts";
import { FakeServer } from "./fakeServer.ts";
import { backend, clock, fromFetch, memoryClipboard, memorySecrets, memoryStorage } from "./helpers.ts";

const PASSWORD = "correct horse battery staple";

test("Sync Now says why it can't sync a locked or signed-out vault", async () => {
  const server = new FakeServer();
  const controller = new Controller({
    http: fromFetch(server.fetch),
    backend,
    secrets: memorySecrets(),
    storage: memoryStorage(),
    clipboard: memoryClipboard(),
    activeUrl: () => null,
    now: clock().now,
  });
  await controller.start();
  await controller.configure("https://vault.test");
  await controller.sync();
  assert.equal(controller.error, "sign in first");

  await controller.signUp("me@example.com", PASSWORD);
  await controller.sync();
  assert.equal(controller.error, null);

  controller.lock();
  await controller.sync();
  assert.equal(controller.error, "unlock Cloud Vault first");

  await controller.unlock(PASSWORD);
  assert.equal(controller.error, null);
});
