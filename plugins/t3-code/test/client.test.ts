import assert from "node:assert/strict";
import { test } from "node:test";

import { Client } from "../src/client.ts";
import { SocketHub } from "../src/rpc.ts";
import type { Thread } from "../src/threads.ts";

const at = (n: number) => new Date(Date.UTC(2026, 11, 25) - n * 1000).toISOString();
const raw = (n: number) => ({ id: `s${n}`, title: `S${n}`, status: "idle", settledOverride: "settled", settledAt: at(n) });

async function stage(count: number) {
  const all = Array.from({ length: count }, (_, n) => raw(n));
  let message: (event: { id: number; data: string }) => void = () => {};
  const asked: any[] = [];
  const hub = new SocketHub({
    open: async () => 1,
    send: async (_id: number, text: string) => {
      const { _tag, id, tag, payload } = JSON.parse(text);
      if (_tag !== "Request") return;
      const say = (value: object) => queueMicrotask(() => message({ id: 1, data: JSON.stringify(value) }));
      if (tag === "orchestration.subscribeShell") {
        const older = count > 25 ? { olderSettled: { before: at(24), asOfSequence: 1, counts: [{ projectId: "p", count: count - 25 }] } } : {};
        return say({ _tag: "Chunk", requestId: id, values: [{ kind: "snapshot", snapshot: { threads: all.slice(0, 25), ...older } }] });
      }
      asked.push(payload);
      const from = all.findIndex((one) => one.settledAt < payload.before.settledAt);
      const threads = from < 0 ? [] : all.slice(from, from + payload.limit);
      say({ _tag: "Exit", requestId: id, exit: { _tag: "Success", value: { threads, counts: payload.limit ? [] : [{ projectId: "p", count: count - 25 }] } } });
    },
    close: () => {},
    onMessage: (listener: any) => (message = listener),
    onClosed: () => {},
  } as any);
  const seen: Array<{ threads: Thread[]; unloaded: number }> = [];
  const client = new Client({
    http: async () => ({ status: 200, body: JSON.stringify({ environmentId: "e", orchestrationProtocolVersion: 2, authenticated: true, capabilities: { shellOlderSettled: true } }) }),
    hub, origin: "http://127.0.0.1:1", id: "e", token: "t",
    events: { state: () => {}, threads: (threads, unloaded) => seen.push({ threads, unloaded }) },
  });
  for (let n = 0; n < 50 && !seen.length; n++) await new Promise(setImmediate);
  return { client, asked, last: () => seen.at(-1)! };
}

test("older settled threads are read from T3 Code only when asked, until none are left", async (t) => {
  const { client, asked, last } = await stage(218);
  t.after(() => client.stop());
  assert.deepEqual([last().threads.length, last().unloaded, asked.length], [25, 193, 0]);
  for (let shown = 50; shown <= 225; shown += 25) {
    await client.showSettled(shown);
    const { threads, unloaded } = last();
    assert.ok(threads.length >= Math.min(shown, 218), `${shown}: ${threads.length}`);
    assert.equal(threads.length + unloaded, 218);
    assert.equal(new Set(threads.map((one) => one.id)).size, threads.length);
  }
  assert.deepEqual([last().threads.length, last().unloaded], [218, 0]);
  assert.ok(asked.every((payload) => payload.limit <= 50));
});

test("a short list has nothing more to load", async (t) => {
  const { client, asked, last } = await stage(12);
  t.after(() => client.stop());
  await client.showSettled(50);
  assert.deepEqual([last().threads.length, last().unloaded, asked.length], [12, 0, 0]);
});
