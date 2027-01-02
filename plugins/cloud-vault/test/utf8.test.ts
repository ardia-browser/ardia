import assert from "node:assert/strict";
import { test } from "node:test";

import { ConflictError } from "../src/api.ts";
import { fromUtf8, utf8 } from "../src/bytes.ts";
import { VaultCryptoError, itemAad, openItem, openItemsBatch, pad, seal } from "../src/crypto.ts";
import type { ItemHeader } from "../src/crypto.ts";
import type { Login } from "../src/items.ts";
import { MAX_BATCH_CHANGES, MAX_PUSH_ATTEMPTS, syncNow } from "../src/sync.ts";
import { Vault } from "../src/vault.ts";
import { PASSWORD, device, login } from "./devices.ts";
import { FakeServer } from "./fakeServer.ts";
import { backend, clock, memoryStorage } from "./helpers.ts";

const platform = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const EDGES = [0x41, 0x7f, 0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc1, 0xc2, 0xdf, 0xe0, 0xe1, 0xed, 0xef, 0xf0, 0xf1, 0xf4, 0xf5];
const DAMAGED: [string, number[]][] = [
  ["above U+10FFFF", [0xf4, 0x90, 0x80, 0x80]],
  ["overlong in three bytes", [0xe0, 0x80, 0x80]],
  ["overlong in four bytes", [0xf0, 0x80, 0x80, 0x80]],
  ["surrogate", [0xed, 0xa0, 0x80]],
  ["lead before ASCII", [0xc2, 0x41]],
  ["three bytes cut short", [0xe2, 0x82]],
  ["four bytes cut short", [0xf1, 0x80, 0x80]],
  ["stray continuation", [0x80]],
];

function decoded(read: () => string): string | null {
  try {
    return read();
  } catch {
    return null;
  }
}

function agrees(bytes: Uint8Array): void {
  const ours = decoded(() => fromUtf8(bytes));
  const theirs = decoded(() => platform.decode(bytes));
  if (ours !== theirs) assert.fail(`${Buffer.from(bytes).toString("hex")}: ${JSON.stringify(ours)} instead of ${JSON.stringify(theirs)}`);
}

function damagedLogin(bytes: number[]): Uint8Array {
  const [before, after] = JSON.stringify({ ...login("Bank", "pass|word"), updatedAt: 1 }).split("|");
  return Uint8Array.from([...utf8(before), ...bytes, ...utf8(after)]);
}

test("fromUtf8 accepts and refuses the same bytes as the platform's strict decoder", () => {
  for (let first = 0; first < 256; first++) {
    agrees(Uint8Array.of(first));
    for (let second = 0; second < 256; second++) agrees(Uint8Array.of(first, second));
  }
  for (const first of EDGES) {
    for (const second of EDGES) {
      for (const third of EDGES) {
        agrees(Uint8Array.of(first, second, third));
        for (const fourth of EDGES) agrees(Uint8Array.of(first, second, third, fourth));
      }
    }
  }
});

test("every Unicode character survives utf8 and fromUtf8", () => {
  for (let start = 0; start <= 0x10ffff; start += 0x1000) {
    let text = "";
    for (let code = start; code < start + 0x1000; code++) if (code < 0xd800 || code > 0xdfff) text += String.fromCodePoint(code);
    assert.ok(fromUtf8(utf8(text)) === text, `characters from U+${start.toString(16)}`);
  }
});

test("an item whose text is damaged is refused, never opened with other characters", async () => {
  const key = new Uint8Array(32).fill(7);
  const header: ItemHeader = { userId: "user-1", itemId: "item-0000000000000001", version: 1, kind: "login" };
  const refused = (error: unknown) => error instanceof VaultCryptoError && error.code === "format";
  for (const [name, bytes] of DAMAGED) {
    const envelope = await seal(backend, key, pad(damagedLogin(bytes)), itemAad(header));
    await assert.rejects(openItem(backend, key, header, envelope), refused, name);
    const batch = await openItemsBatch(backend, key, [{ header, envelope }, { header, envelope }]);
    assert.ok(batch.every((result) => !result.ok && refused(result.error)), name);
  }
});

test("damaged text from the server never replaces a good copy and is set aside on other devices", async () => {
  const server = new FakeServer();
  const a = await device(server, "utf8@example.com", true);
  const good = await a.vault.save("login", login("Good", "fine"));
  const bank = await a.vault.save("login", login("Bank", "password"));
  await syncNow(a.vault, a.api);
  const user = server.user("utf8@example.com");
  const held = user.items.get(bank.id)!;
  const version = held.version + 1;
  const header = { userId: a.vault.state.userId, itemId: bank.id, version, kind: "login" };
  const data = await seal(backend, a.vault.vaultKey!, pad(damagedLogin([0xc2, 0x41])), itemAad(header));
  user.items.set(bank.id, { ...held, version, revision: ++user.cursor, data });

  await syncNow(a.vault, a.api);
  assert.equal((a.vault.items.get(bank.id)?.data as Login).password, "password");

  const b = await device(server, "utf8@example.com", false);
  await syncNow(b.vault, b.api);
  assert.ok(b.vault.items.has(good.id));
  assert.ok(!b.vault.items.has(bank.id));
  assert.deepEqual([...b.vault.damaged], [bank.id]);

  const state = structuredClone(a.vault.state);
  state.envelopes[bank.id] = { ...state.envelopes[bank.id], version, data };
  const reopened = new Vault(backend, a.storage, state);
  await reopened.unlock(PASSWORD);
  assert.deepEqual([...reopened.items.keys()], [good.id]);
  assert.deepEqual([...reopened.damaged], [bank.id]);
});

test("edits that conflict with damaged server copies stay queued while every other edit uploads", async () => {
  const server = new FakeServer();
  const a = await device(server, "queue@example.com", true);
  const user = server.user("queue@example.com");
  const broken: [string, string][] = [];
  for (let n = 0; n < 4; n++) broken.push([(await a.vault.save("login", login(`Bank ${n}`, "password"))).id, `edit ${n}`]);
  await syncNow(a.vault, a.api);
  for (const [n, [id]] of broken.entries()) {
    const held = user.items.get(id)!;
    const version = held.version + 1;
    const header = { userId: a.vault.state.userId, itemId: id, version, kind: "login" };
    const data = n % 2 ? "AAAA" : await seal(backend, a.vault.vaultKey!, pad(damagedLogin([0xc2, 0x41])), itemAad(header));
    user.items.set(id, { ...held, version, revision: ++user.cursor, data });
  }
  server.conflictBudget = 1;
  for (const [id, password] of broken) await a.vault.save("login", login("Bank", password), id);
  const healthy = await a.vault.save("login", login("Healthy", "fine"));

  for (let round = 0; round < 2; round++) {
    await assert.rejects(syncNow(a.vault, a.api), /kept changing/);
    assert.ok(user.items.has(healthy.id));
    assert.deepEqual(Object.keys(a.vault.state.pending).sort(), broken.map(([id]) => id).sort());
    for (const [id, password] of broken) {
      assert.equal(a.vault.state.pending[id].baseVersion, 1);
      assert.equal(a.vault.state.envelopes[id].version, 1);
      assert.equal((a.vault.items.get(id)?.data as Login).password, password);
    }
  }
});

test("a server that keeps calling an edit both missing and damaged is given up on after the usual attempts", async () => {
  const server = new FakeServer();
  const a = await device(server, "hostile@example.com", true);
  const item = await a.vault.save("login", login("Bank", "password"));
  let calls = 0;
  a.api.sync = async (_since, changes) => {
    if (++calls > 20) throw new Error("the push never gave up");
    const [{ id, kind }] = changes;
    throw new ConflictError({ missing: [id], conflicts: [{ id, kind, version: 9, revision: 9, deleted: false, data: "AAAA", updatedAt: "2026-12-07T12:00:00Z" }] });
  };
  await assert.rejects(syncNow(a.vault, a.api), /kept changing/);
  assert.equal(calls, MAX_PUSH_ATTEMPTS);
  assert.equal(a.vault.items.size, 1);
  assert.ok(!a.vault.items.has(item.id));
});

test("an edit rebased past a truncated reply, because another device saved again meanwhile, still uploads", async () => {
  const server = new FakeServer();
  const time = clock();
  const a = await device(server, "race@example.com", true, time);
  const ids: string[] = [];
  for (const title of ["One", "Two"]) ids.push((await a.vault.save("login", login(title, "first"))).id);
  await syncNow(a.vault, a.api);
  const b = await device(server, "race@example.com", false, clock());
  await syncNow(b.vault, b.api);
  for (const id of ids) await b.vault.save("login", login("Other", "theirs"), id);
  await syncNow(b.vault, b.api);
  time.advance(60_000);
  for (const id of ids) await a.vault.save("login", login("Mine", "ours"), id);
  server.conflictBudget = 1;
  const send = a.api.sync.bind(a.api);
  const pull = a.api.pull.bind(a.api);
  let truncated = 0;
  a.api.pull = async () => ({ items: [], nextRevision: 0, hasMore: false });
  a.api.sync = async (since, changes) => {
    try {
      return await send(since, changes);
    } catch (error) {
      if (error instanceof ConflictError && error.truncated && ++truncated === 1) {
        await b.vault.save("login", login("Other", "theirs again"), error.stale[0].id);
        await syncNow(b.vault, b.api);
        a.api.pull = pull;
      }
      throw error;
    }
  };
  await syncNow(a.vault, a.api);
  assert.equal(truncated, 1);
  assert.deepEqual(a.vault.state.pending, {});
  await syncNow(b.vault, b.api);
  for (const id of ids) assert.equal((b.vault.items.get(id)?.data as Login).password, "ours");
});

test("three full batches of damaged conflicts never keep a healthy edit behind them from uploading", async () => {
  const server = new FakeServer();
  const a = await device(server, "many@example.com", true);
  const user = server.user("many@example.com");
  const ids: string[] = [];
  for (let n = 0; n <= MAX_BATCH_CHANGES * 2; n++) ids.push((await a.vault.save("login", login(`Bank ${n}`, "password"))).id);
  await syncNow(a.vault, a.api);
  for (const id of ids) {
    const held = user.items.get(id)!;
    user.items.set(id, { ...held, version: held.version + 1, revision: ++user.cursor, data: "AAAA" });
    await a.vault.save("login", login("Bank", "edit"), id);
  }
  const healthy = await a.vault.save("login", login("Healthy", "fine"));
  await assert.rejects(syncNow(a.vault, a.api), /kept changing/);
  assert.ok(user.items.has(healthy.id));
  assert.deepEqual(Object.keys(a.vault.state.pending).sort(), ids.sort());
});

test("whatever mix of copies the server holds, only edits whose copy can't be opened stay queued", async () => {
  const server = new FakeServer();
  const time = clock();
  const a = await device(server, "mix@example.com", true, time);
  const user = server.user("mix@example.com");
  const ids: string[] = [];
  for (let n = 0; n < 3; n++) ids.push((await a.vault.save("login", login(`Site ${n}`, "first"))).id);
  await syncNow(a.vault, a.api);
  const synced = structuredClone(a.vault.state);
  const originals = structuredClone([...user.items]);
  const start = user.cursor;
  const newer = new Map<string, string>();
  for (const id of ids) newer.set(id, (await a.vault.seal(id, "login", { ...login("Site", "theirs"), updatedAt: time.now() } as Login, 1, time.now())).data);
  time.advance(60_000);
  for (const id of ids) await a.vault.save("login", login("Site", "ours"), id);
  const edited = structuredClone({ ...synced, pending: a.vault.state.pending });
  const key = a.vault.vaultKey!.slice();
  const pull = a.api.pull.bind(a.api);

  const KINDS = ["same", "newer", "damaged", "missing"] as const;
  for (let mix = 0; mix < KINDS.length ** ids.length; mix++) {
    const kinds = ids.map((_, n) => KINDS[Math.floor(mix / KINDS.length ** n) % KINDS.length]);
    for (const conflictBudget of [1, Number.MAX_SAFE_INTEGER]) {
      for (const pageSize of [1, 200]) {
        const name = `${kinds} budget ${conflictBudget} page ${pageSize}`;
        user.items = new Map(structuredClone(originals));
        user.cursor = start;
        for (const [n, id] of ids.entries()) {
          const held = user.items.get(id)!;
          if (kinds[n] === "missing") user.items.delete(id);
          else if (kinds[n] !== "same") user.items.set(id, { ...held, version: 2, revision: ++user.cursor, data: kinds[n] === "newer" ? newer.get(id)! : "AAAA" });
        }
        server.conflictBudget = conflictBudget;
        a.api.pull = (since) => pull(since, pageSize);
        const vault = new Vault(backend, memoryStorage(), structuredClone(edited), time.now);
        vault["install"](key.slice(), vault.lockGeneration);
        await vault.decryptAll();
        const stuck = ids.filter((_, n) => kinds[n] === "damaged");
        if (stuck.length) await assert.rejects(syncNow(vault, a.api), /kept changing/, name);
        else await syncNow(vault, a.api);
        assert.deepEqual(Object.keys(vault.state.pending).sort(), [...stuck].sort(), name);
        for (const id of stuck) assert.deepEqual([vault.state.pending[id].baseVersion, vault.state.envelopes[id].version], [1, 1], name);
        assert.deepEqual([...vault.items.values()].filter((item) => (item.data as Login).password === "ours").length, ids.length, name);
        for (const [id, item] of user.items) if (!stuck.includes(id)) assert.equal(((await vault.open(id, item.kind, item.version, item.data!)) as Login).password, "ours", name);
        assert.equal(user.items.size, ids.length, name);
      }
    }
  }
});
