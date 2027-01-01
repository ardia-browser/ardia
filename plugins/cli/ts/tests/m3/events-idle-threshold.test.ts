import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { parseCommand } from "../../src/commands.ts";
import type { Context } from "../../src/runner.ts";
import { FakeArdia } from "../fake-ardia.ts";

test("events refuses an idle event without --idle instead of waiting for nothing", async () => {
  const folder = fs.mkdtempSync(path.join("/tmp", "ei-"));
  const ardia = await new FakeArdia(path.join(folder, "ArdiaControl.sock")).start();
  ardia.replies.set("subscribe", () => {
    for (const socket of ardia.sockets) socket.end();
    return true;
  });
  const said: string[] = [];
  const context = { complain: (text: string) => said.push(text), committed: () => {}, noteErrorCode: () => {} } as unknown as Context;
  const events = (...argv: string[]) => parseCommand(["events", "--data-dir", folder, ...argv])?.command.run(context);
  try {
    assert.equal(await events("tab.opened", "user.idle"), 1);
    assert.deepEqual(said, ["ardia events: user.idle needs an idle threshold, like --idle 30m"]);
    assert.equal(ardia.of("subscribe").length, 0);
    await events("--idle", "30m", "user.idle");
    await events();
    assert.deepEqual(ardia.of("subscribe").map((request) => request.params), [
      { events: ["user.idle"], idle: { tab: [1800], user: [1800] } },
      { events: ["*"] },
    ]);
  } finally {
    await ardia.stop();
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
