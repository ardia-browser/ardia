import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { test } from "bun:test";
import "./libc-loaded.ts";
import { hookFrom } from "../src/hooks/model.ts";
import { Service } from "../src/hooks/service.ts";
import type { JsonObject, Value } from "../src/json.ts";
import { FakeArdia, until } from "./fake-ardia.ts";

const ARDIA = path.join(import.meta.dir, "..", "dist", "ardia-ts");
const BROADCAST = ["bookmarks.changed", "history.removed", "download.changed", "profile.changed", "permission.prompted", "menu.opened"];
const NAMED_ONLY = ["password.prompted", "challenge.shown", "challenge.cleared"];
const ADDED = [...BROADCAST, ...NAMED_ONLY];

const hook = (name: string, on: readonly string[]) => hookFrom(new Map<string, Value>([["name", name], ["on", [...on]], ["run", ["/bin/true"]]]));
const sent = (event: string): JsonObject => new Map<string, Value>([["event", event], ["data", new Map<string, Value>()]]);

test("ardia events subscribes to every event added since page.error", async () => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join("/tmp", "en-")));
  const ardia = await new FakeArdia(path.join(dir, "ArdiaControl.sock")).start();
  try {
    const child = spawn(ARDIA, ["events", "--json", "--data-dir", dir, ...ADDED], { env: { ...process.env, HOME: dir }, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    let ended = false;
    const closed = new Promise<void>((resolve) => child.on("close", () => { ended = true; resolve(); }));
    await until(() => ended || ardia.subscribers.size > 0);
    ardia.send({ event: "history.removed", time: 1, data: { all: true } });
    for (const socket of ardia.sockets) socket.end();
    await closed;
    assert.doesNotMatch(stderr, /unknown event/);
    assert.deepEqual(ardia.requests.find((request) => request.method === "subscribe")?.params?.events, ADDED);
    assert.equal(stdout, '{"event":"history.removed","time":1,"data":{"all":true}}\n');
  } finally {
    await ardia.stop();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a hook can name every event added since page.error, and gets it", () => {
  for (const event of ADDED) assert.equal(hook("named", [event]).wants(sent(event)), true, event);
});

test("a * hook gets the broadcast events and never a named-only one another hook asked for", () => {
  const all = hook("all", ["*"]);
  for (const event of BROADCAST) assert.equal(all.wants(sent(event)), true, event);
  for (const event of NAMED_ONLY) assert.equal(all.wants(sent(event)), false, event);
});

test("the runner asks for named-only events beside *", () => {
  const service = new Service("/nowhere", { write() {}, close() {} }, true, () => Promise.reject(new Error("unused")));
  service.setHooks([hook("all", ["*"]), hook("named", NAMED_ONLY)]);
  assert.deepEqual(new Set(service.eventNames()), new Set(["*", ...NAMED_ONLY]));
});
