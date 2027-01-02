import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { parseCommand } from "../../src/commands.ts";
import type { Context } from "../../src/runner.ts";
import { FakeArdia } from "../fake-ardia.ts";

const IDLE_EVENTS = ["user.idle", "user.active", "tab.idle", "tab.resumed"] as const;

test("events refuses every idle event without --idle and accepts valid subscriptions", async () => {
  const folder = fs.mkdtempSync(path.join("/tmp", "ei-"));
  const ardia = await new FakeArdia(path.join(folder, "ArdiaControl.sock")).start();
  ardia.replies.set("subscribe", () => {
    setImmediate(() => {
      for (const socket of ardia.sockets) socket.end();
    });
    return true;
  });
  const said: string[] = [];
  const context = {
    complain: (text: string) => said.push(text),
    committed: () => {},
    noteErrorCode: () => {},
  } as unknown as Context;
  const events = (...argv: string[]) => {
    const route = parseCommand(["events", "--data-dir", folder, ...argv]);
    assert.ok(route);
    return route.command.run(context);
  };
  try {
    for (const name of IDLE_EVENTS) {
      said.length = 0;
      assert.equal(await events(name), 1);
      assert.deepEqual(said, [`ardia events: ${name} needs an idle threshold, like --idle 30m`]);
    }
    said.length = 0;
    assert.equal(await events("tab.opened", "user.idle"), 1);
    assert.deepEqual(said, ["ardia events: user.idle needs an idle threshold, like --idle 30m"]);
    said.length = 0;
    assert.equal(await events("*", "tab.resumed"), 1);
    assert.deepEqual(said, ["ardia events: tab.resumed needs an idle threshold, like --idle 30m"]);
    assert.equal(ardia.of("subscribe").length, 0);
    assert.equal(ardia.connections, 0);
    for (const name of IDLE_EVENTS) {
      await events("--idle", "30m", name);
    }
    await events();
    await events("*");
    await events("tab.opened");
    assert.deepEqual(
      ardia.of("subscribe").map((request) => request.params),
      [
        { events: ["user.idle"], idle: { tab: [1800], user: [1800] } },
        { events: ["user.active"], idle: { tab: [1800], user: [1800] } },
        { events: ["tab.idle"], idle: { tab: [1800], user: [1800] } },
        { events: ["tab.resumed"], idle: { tab: [1800], user: [1800] } },
        { events: ["*"] },
        { events: ["*"] },
        { events: ["tab.opened"] },
      ],
    );
  } finally {
    await ardia.stop();
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
