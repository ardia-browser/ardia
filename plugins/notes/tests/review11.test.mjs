import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load, until } from "./support/build.mjs";
import { memorySink } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;

function world({ broken = new Set() } = {}) {
  const storage = new Map();
  const sinks = new Map();
  let gate = null;
  const appleNotes = {
    request: async () => true,
    folders: async () => {
      if (gate) await gate.promise;
      return [];
    },
    notes: async () => ({ total: 0, notes: [] }),
  };
  const imports = new M.Imports({
    host: { files: M.nodeFiles({ data: mkdtempSync(join(tmpdir(), "notes-review11-")) }), folders: null, storage: { get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined), set: async (k, v) => void storage.set(k, structuredClone(v)) }, appleNotes },
    now: () => Date.now(),
    log: () => {},
    target: async (ws) => {
      if (broken.has(ws)) throw new Error(`${ws} didn't open`);
      if (!sinks.has(ws)) sinks.set(ws, memorySink());
      return sinks.get(ws).sink;
    },
    opened: () => {},
  });
  return {
    storage,
    imports,
    hold() {
      let release;
      gate = { promise: new Promise((r) => (release = r)) };
      return () => {
        gate = null;
        release();
      };
    },
  };
}

const done = (w, job) =>
  until(() => {
    const j = w.imports.status(job);
    return j && ["done", "failed", "cancelled"].includes(j.state) ? j : null;
  }, 5000, "import ends");

test("6a: an import in another workspace never clears the journal of one that couldn't be cleaned up", async () => {
  const w = world({ broken: new Set(["wsxxxxxxxxxx"]) });
  const journal = { id: "abcdefabcdef", source: "notion", workspace: "wsxxxxxxxxxx", root: null, title: "Notion import", startedAt: 1, rootChunks: 1 };
  w.storage.set("importRunning", journal);
  w.storage.set("importRunning.roots.0", ["aaaaaaaaaaaa"]);
  w.storage.set("importRunning.chunks", 1);
  const { job } = await w.imports.start("wsyyyyyyyyyy", "apple-notes", "app");
  assert.equal((await done(w, job)).state, "done");
  await until(() => w.imports.status(job)?.finishedAt && !(w.storage.get("importRunning.index") ?? []).includes(job), 5000, "the finished import's own journal goes");
  assert.deepEqual(w.storage.get("importRunning"), journal, "the journal that couldn't be cleaned up stays");
  assert.deepEqual(w.storage.get("importRunning.roots.0"), ["aaaaaaaaaaaa"]);
});

test("6b: an earlier import's cleanup never erases the journal of the next one still reading", async () => {
  const w = world();
  const release = w.hold();
  const first = (await w.imports.start("wsyyyyyyyyyy", "apple-notes", "app")).job;
  release();
  await until(() => ["done", "failed"].includes(w.imports.status(first)?.state), 5000, "the first import is done");
  const hold = w.hold();
  const second = (await w.imports.start("wsyyyyyyyyyy", "apple-notes", "app")).job;
  assert.equal(w.imports.status(second).state, "reading");
  await until(() => w.storage.get(`importRunning.${first}`) === null, 5000, "the first import cleans up after itself");
  assert.equal(w.storage.get(`importRunning.${second}`)?.id, second, "the second import's journal is still there while it reads");
  assert.ok(w.storage.get("importRunning.index").includes(second));
  hold();
  await done(w, second);
  await until(() => w.storage.get(`importRunning.${second}`) === null, 5000, "the second cleans up its own");
  assert.deepEqual(w.storage.get("importRunning.index"), []);
});
