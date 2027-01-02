import assert from "node:assert/strict";
import { test } from "node:test";

import { Commands } from "../src/command.ts";
import type { ProcessPort } from "../src/command.ts";
import { helperPort, localOrigins, nodeChoices, t3Choices } from "../src/machines.ts";
import type { Machine } from "../src/machines.ts";
import { Store } from "../src/store.ts";
import type { Host } from "../src/store.ts";

const MAC: Machine = { id: "env-1", label: "Mac", origin: "http://127.0.0.1:3773", kind: "local" };
const AIR: Machine = { id: "env-2", label: "Air", origin: "http://192.168.1.5:3773", kind: "network" };
const CODE = JSON.stringify({ credential: "code-12345" });

function stage(change: { saved?: Machine[]; panel?: boolean } = {}) {
  const world = {
    at: new Map([[MAC.origin, MAC.id], [AIR.origin, AIR.id]]),
    tokens: new Map<string, string>(),
    good: "token-1",
    redeemed: 0,
    cli: { out: CODE as string | null, why: "", started: true },
    helper: "",
    runtime: null as string | null,
    files: new Map<string, any>([["settings.json", { machines: (change.saved ?? []).map((machine) => ({ ...machine, sync: true })), panel: change.panel }]]),
    docks: [] as number[],
    calls: [] as string[],
    seen: [] as string[],
  };
  const host: Host = {
    http: async (url, init: any) => {
      const { origin, pathname } = new URL(url);
      const id = world.at.get(origin);
      if (!id) throw new Error("refused");
      if (pathname === "/oauth/token") {
        world.redeemed++;
        return init.body.includes("code-12345") ? { status: 200, body: JSON.stringify({ access_token: world.good }) } : { status: 400, body: "{}" };
      }
      if (pathname === "/api/auth/session") return { status: 200, body: JSON.stringify({ authenticated: init.headers.authorization === `Bearer ${world.good}` }) };
      return { status: 200, body: JSON.stringify({ environmentId: id, label: "Mac" }) };
    },
    run: async (choices) => (choices[0][0] === "t3" ? world.cli : { out: null, why: "", started: false }),
    home: "/home/me",
    runtime: async () => world.runtime,
    panel: {
      open: async () => {
        world.docks.push(world.calls.push("open"));
        return world.docks.at(-1)!;
      },
      close: async (handle) => {
        world.calls.push("close");
        world.docks = world.docks.filter((one) => one !== handle);
      },
    },
    startHelper: async ({ port }) => {
      if (world.helper) throw new Error(world.helper);
      return { port, paint: () => {}, pages: async () => [], stop: () => {} };
    },
    startFeed: (_machine, _token, events) => {
      events.state("online", "");
      return { act: async () => {}, showSettled: async () => {}, stop: () => {} };
    },
    secrets: { get: async (key) => world.tokens.get(key) ?? null, set: async (key, value) => void world.tokens.set(key, value), remove: async (key) => void world.tokens.delete(key) },
    sidebar: { tabs: () => [], window: () => null, hasWindow: () => false, restore: async () => ({ tabIds: [], groupIds: [] }), apply: async () => {}, folders: async () => [], remove: async () => {}, buttons: () => {}, activate: async () => {}, navigate: async () => {} } as unknown as Host["sidebar"],
    open: async () => {},
    reload: async () => {},
    notify: (title) => void world.calls.push(title),
    theme: () => ({ dark: true, tokens: {} }),
    look: async () => ({ spaces: [] }),
    read: async (name) => world.files.get(name) ?? null,
    write: async (name, value) => void world.files.set(name, structuredClone(value)),
    now: () => 0,
  };
  const store = new Store(host);
  return { world, store };
}

test("Connect says so at once, then the machine is online and listed once", async () => {
  const { store, world } = stage();
  await store.start();
  assert.deepEqual(store.choices(), [MAC]);
  const going = store.connect(MAC);
  assert.equal(store.note(MAC), "Connecting…");
  assert.equal(await going, "connected");
  assert.equal(store.note(store.machines[0]), "");
  assert.deepEqual([store.machines.map((one) => one.state), store.choices(), world.tokens.get(MAC.id)], [["online"], [], "token-1"]);
});

test("a failed page helper shows its reason, and trying again reuses the sign-in", async () => {
  const { store, world } = stage();
  await store.start();
  world.helper = "The page helper stopped.";
  assert.equal(await store.connect(MAC), "failed");
  assert.equal(store.note(store.machines[0]), "The page helper stopped.");
  world.helper = "";
  assert.equal(await store.connect(store.machines[0]), "connected");
  assert.deepEqual([world.redeemed, store.machines[0].state, store.note(store.machines[0])], [1, "online", ""]);
});

test("every way Connect can be refused is said on the machine's own row", async () => {
  const { store, world } = stage();
  await store.start();
  world.cli = { out: null, why: "", started: false };
  assert.equal(await store.connect(MAC), "code");
  assert.match(store.note(MAC), /can't find the t3 command/);
  world.cli = { out: null, why: "database is locked", started: true };
  assert.equal(await store.connect(MAC), "code");
  assert.match(store.note(MAC), /database is locked/);
  assert.equal(await store.connect(AIR), "code");
  assert.match(store.note(AIR), /Run t3 pair/);
  assert.equal(await store.connect(AIR, "wrong"), "code");
  assert.match(store.note(AIR), /expired/);
  world.at.clear();
  assert.equal(await store.connect(MAC), "failed");
  assert.match(store.note(MAC), /isn't running on this computer/);
  assert.equal(await store.connect(AIR), "failed");
  assert.match(store.note(AIR), /192\.168\.1\.5:3773/);
  assert.equal(store.busy.size, 0);
});

test("a revoked sign-in is replaced instead of reused", async () => {
  const { store, world } = stage();
  world.tokens.set(MAC.id, "old");
  await store.start();
  assert.equal(await store.connect(MAC), "connected");
  assert.deepEqual([world.redeemed, world.tokens.get(MAC.id)], [1, "token-1"]);
});

test("a running T3 Code is found on the port it wrote down, also after it moved", async () => {
  assert.equal(localOrigins('{"port":41000}')[0], "http://127.0.0.1:41000");
  for (const bad of [null, "", "{}", '{"port":"1"}', '{"port":70000}']) assert.equal(localOrigins(bad)[0], MAC.origin);
  const { store, world } = stage({ saved: [MAC] });
  world.tokens.set(MAC.id, "token-1");
  world.at = new Map([["http://127.0.0.1:41000", MAC.id]]);
  world.runtime = '{"port":41000}';
  await store.start();
  assert.deepEqual(store.machines.map((one) => [one.origin, one.state]), [["http://127.0.0.1:41000", "online"]]);
});

test("the side panel opens, closes and stays how it was left", async () => {
  const { store, world } = stage();
  await store.start();
  await new Promise(setImmediate);
  assert.equal(world.docks.length, 1);
  store.setPanel(false);
  store.setPanel(true);
  store.setPanel(false);
  await new Promise(setImmediate);
  assert.equal(world.docks.length, 0);
  assert.equal(world.files.get("settings.json").panel, false);
  const later = stage({ panel: false });
  await later.store.start();
  await new Promise(setImmediate);
  assert.equal(later.world.docks.length, 0);
  await later.store.newThread();
  await new Promise(setImmediate);
  assert.equal(later.world.docks.length, 1);
});

test("a view that has gone away can't break the others", () => {
  const { store } = stage();
  let drawn = 0;
  store.watch(() => {
    throw new Error("unmounted");
  });
  store.watch(() => drawn++);
  store.setOn(false);
  store.setOn(true);
  assert.equal(drawn, 2);
});

test("commands are tried in the usual folders and inside the app, and the last reason is kept", async () => {
  let output: Parameters<ProcessPort["onOutput"]>[0] = () => {};
  let ended: Parameters<ProcessPort["onExit"]>[0] = () => {};
  const tried: string[] = [];
  const works = new Map<string, { code: number; out?: string; err?: string }>();
  const commands = new Commands({
    spawn: async (command) => {
      tried.push(command);
      const how = works.get(command);
      if (!how) throw new Error(`${command} wasn't found on PATH`);
      const id = tried.length;
      setImmediate(() => {
        if (how.out) output({ id, stream: "stdout", data: how.out });
        if (how.err) output({ id, stream: "stderr", data: how.err });
        ended({ id, code: how.code });
      });
      return { id };
    },
    closeStdin: () => {},
    kill: async () => {},
    onOutput: (listener) => (output = listener),
    onExit: (listener) => (ended = listener),
  });
  const choices = t3Choices("/home/me", ["auth"]);
  assert.deepEqual(await commands.first(choices), { out: null, why: "", started: false });
  works.set("/home/me/.t3/bin/t3", { code: 1, err: "first\n\u001b[31mdatabase is locked\u001b[0m\n" });
  assert.deepEqual(await commands.first(choices), { out: null, why: "database is locked", started: true });
  works.set("/Applications/T3 Code (Nightly).app/Contents/MacOS/T3 Code (Nightly)", { code: 0, out: "ok" });
  assert.equal((await commands.first(choices)).out, "ok");
  assert.ok(tried.includes("/home/me/.local/bin/t3"));
  assert.ok(nodeChoices("/home/me", []).some(([command]) => command === "/opt/homebrew/bin/node"));
  assert.notEqual(helperPort(MAC.id), helperPort(AIR.id));
});

test("starting up never drops the saved machines", async () => {
  const { store, world } = stage({ saved: [MAC, AIR] });
  await store.start();
  await new Promise(setImmediate);
  assert.equal(world.docks.length, 1);
  assert.deepEqual(world.files.get("settings.json").machines.map((one: Machine) => one.id), [MAC.id, AIR.id]);
});
