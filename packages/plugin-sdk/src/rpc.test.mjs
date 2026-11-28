import { test } from "node:test";
import assert from "node:assert/strict";
import { createRpc, MAX_IN_FLIGHT, MAX_IN_FLIGHT_BYTES, MAX_QUEUED, PluginError, readReplyBytes, utf8Length } from "./rpc.ts";

test("rpc keeps at most MAX_IN_FLIGHT requests unanswered and sends the rest as replies come back", async () => {
  const sent = [];
  let unanswered = 0;
  let peak = 0;
  const rpc = createRpc({
    send: (line) => {
      sent.push(JSON.parse(line));
      unanswered++;
      peak = Math.max(peak, unanswered);
    },
    onLine: () => {},
  });
  const calls = Array.from({ length: 200 }, (_, i) => rpc.request("files.read", { i }));
  assert.equal(sent.length, MAX_IN_FLIGHT);
  assert.equal(rpc.pendingCount(), 200);
  let answered = 0;
  while (answered < sent.length) {
    const msg = sent[answered++];
    unanswered--;
    rpc.takeReply({ id: msg.id, result: msg.params.i });
    assert.ok(unanswered <= MAX_IN_FLIGHT);
  }
  assert.deepEqual(await Promise.all(calls), Array.from({ length: 200 }, (_, i) => i));
  assert.equal(sent.length, 200);
  assert.equal(peak, MAX_IN_FLIGHT);
  assert.ok(MAX_IN_FLIGHT < 32);
  assert.equal(rpc.pendingCount(), 0);
});

test("closing the rpc rejects queued requests that were never sent", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line) => sent.push(line), onLine: () => {} });
  const calls = Array.from({ length: MAX_IN_FLIGHT + 5 }, () => rpc.request("x"));
  rpc.close(new Error("gone"));
  const results = await Promise.allSettled(calls);
  assert.equal(sent.length, MAX_IN_FLIGHT);
  assert.ok(results.every((r) => r.status === "rejected" && r.reason.message === "gone"));
});

test("rpc keeps the bytes of unanswered requests and their expected replies under its budget, and always sends one", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line) => sent.push(JSON.parse(line)), onLine: () => {} });
  const chunk = 4 << 20;
  const reads = Array.from({ length: 14 }, (_, i) => rpc.request("files.read", { i, length: chunk }, { replyBytes: readReplyBytes(chunk) }));
  const perRead = readReplyBytes(chunk);
  assert.ok(perRead > chunk * 1.33, "a read's reply is counted as its base64");
  assert.equal(sent.length, Math.floor(MAX_IN_FLIGHT_BYTES / perRead), "only as many 4 MiB reads as the budget holds go out at once");
  assert.ok(rpc.inFlightBytes() <= MAX_IN_FLIGHT_BYTES);
  let answered = 0;
  while (answered < sent.length) {
    const msg = sent[answered++];
    rpc.takeReply({ id: msg.id, result: msg.params.i });
    assert.ok(rpc.inFlightBytes() <= MAX_IN_FLIGHT_BYTES);
  }
  assert.deepEqual(await Promise.all(reads), Array.from({ length: 14 }, (_, i) => i));
  assert.equal(rpc.inFlightBytes(), 0);
  const huge = rpc.request("files.write", { data: "x".repeat(MAX_IN_FLIGHT_BYTES + 10) });
  const small = rpc.request("ping");
  assert.equal(sent.length, 15, "a request over the whole budget still goes out when nothing else is in flight, and what follows waits for it");
  rpc.takeReply({ id: sent[14].id, result: "big" });
  assert.equal(sent.length, 16);
  rpc.takeReply({ id: sent[15].id, result: "pong" });
  assert.deepEqual(await Promise.all([huge, small]), ["big", "pong"]);
});

test("a request whose send throws gives its budget back", async () => {
  let refuse = true;
  const sent = [];
  const rpc = createRpc({
    send: (line) => {
      if (refuse) throw new Error("Ardia isn't reading, so the line was dropped");
      sent.push(JSON.parse(line));
    },
    onLine: () => {},
  });
  await assert.rejects(rpc.request("files.read", {}, { replyBytes: 8 << 20 }), /isn't reading/);
  assert.equal(rpc.inFlightBytes(), 0);
  refuse = false;
  const next = rpc.request("x");
  assert.equal(sent.length, 1);
  rpc.takeReply({ id: sent[0].id, result: 1 });
  assert.equal(await next, 1);
});

test("codex S4: a protocol reply goes out at once while bulk reads hold every slot and byte of their own", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line) => sent.push(JSON.parse(line)), onLine: () => {} });
  const chunk = 4 << 20;
  const reads = Array.from({ length: 40 }, (_, i) => rpc.request("files.read", { i, length: chunk }, { replyBytes: readReplyBytes(chunk) }));
  const readsSent = sent.length;
  assert.ok(readsSent < 40, "bulk reads are paced");
  const reply = rpc.request("result", { call: "c1", result: 1 }, { protocol: true });
  assert.equal(sent.length, readsSent + 1, "the result isn't queued behind the reads");
  assert.equal(sent.at(-1).method, "result");
  rpc.takeReply({ id: sent.at(-1).id, result: { ok: true } });
  assert.deepEqual(await reply, { ok: true });
  rpc.close(new Error("done"));
  await Promise.allSettled(reads);
});

test("codex S4: a queued protocol reply whose call was cancelled is dropped, never sent", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line) => sent.push(JSON.parse(line)), onLine: () => {} });
  const held = Array.from({ length: 8 }, (_, i) => rpc.request("result", { call: `h${i}` }, { protocol: true }));
  assert.equal(sent.length, 8);
  let cancelled = false;
  const late = rpc.request("result", { call: "late" }, { protocol: true, dropIf: () => cancelled });
  assert.equal(sent.length, 8, "the ninth waits for a slot");
  cancelled = true;
  rpc.takeReply({ id: sent[0].id, result: null });
  assert.equal(await late, undefined);
  assert.ok(!sent.some((m) => m.params.call === "late"));
  rpc.close(new Error("done"));
  await Promise.allSettled(held);
});

test("codex round 2 S4: a protocol reply asks the native channel to send it ahead of bulk lines, and budgets count UTF-8 bytes", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line, urgent) => sent.push({ message: JSON.parse(line), urgent: urgent === true }), onLine: () => {} });
  rpc.request("files.write", { data: "x" }).catch(() => {});
  rpc.request("result", { call: "c" }, { protocol: true }).catch(() => {});
  assert.deepEqual(sent.map((s) => [s.message.method, s.urgent]), [["files.write", false], ["result", true]]);
  assert.equal(utf8Length("aé€😀"), 1 + 2 + 3 + 4);
  const wide = "€".repeat(1 << 20);
  const bulkOnly = createRpc({ send: () => {}, onLine: () => {} });
  bulkOnly.request("files.write", { data: wide }).catch(() => {});
  bulkOnly.request("files.write", { data: wide }).catch(() => {});
  assert.ok(bulkOnly.inFlightBytes() >= 3 << 20, "a megabyte of € counts as 3 MiB, not 1");
  rpc.close(new Error("done"));
  bulkOnly.close(new Error("done"));
});

test("codex round 3 S4: a lane's queue is bounded; past it a call fails clearly instead of buffering", async () => {
  const rpc = createRpc({ send: () => {}, onLine: () => {} });
  const held = Array.from({ length: MAX_IN_FLIGHT + MAX_QUEUED.bulk }, (_, i) => rpc.request("files.read", { i }).catch(() => {}));
  await assert.rejects(rpc.request("files.read", {}), (error) => error instanceof PluginError && error.code === "busy");
  const reply = rpc.request("result", { call: "c" }, { protocol: true });
  assert.equal(rpc.pendingCount(), held.length + 1, "the protocol lane still takes a reply");
  rpc.close(new Error("done"));
  await Promise.allSettled([...held, reply]);
});

test("codex round 6: a request with a deadline that Ardia never answers ends at the deadline, in flight or queued, and frees its slot", async () => {
  const sent = [];
  const rpc = createRpc({ send: (line) => sent.push(JSON.parse(line)), onLine: () => {} });
  const fillers = Array.from({ length: MAX_IN_FLIGHT }, () => rpc.request("files.read", {}));
  const queued = rpc.request("files.unwatch", { watch: "q" }, { deadlineMs: 20 });
  const inFlight = rpc.request("files.unwatch", { watch: "w" }, { protocol: true, deadlineMs: 20 });
  assert.equal(rpc.pendingCount(), MAX_IN_FLIGHT + 2);
  const outcomes = await Promise.allSettled([queued, inFlight]);
  for (const o of outcomes) {
    assert.equal(o.status, "rejected");
    assert.equal(o.reason.code, "timeout");
  }
  assert.equal(rpc.pendingCount(), MAX_IN_FLIGHT, "neither stays pending");
  assert.equal(sent.some((m) => m.params?.watch === "q"), false, "a queued request past its deadline is never sent");
  const late = sent.find((m) => m.params?.watch === "w");
  assert.equal(rpc.takeReply({ id: late.id, result: { ok: true } }), true, "a late reply is taken and dropped");
  for (const m of sent.filter((m) => m.method === "files.read")) rpc.takeReply({ id: m.id, result: null });
  await Promise.all(fillers);
  assert.equal(rpc.pendingCount(), 0);
});
