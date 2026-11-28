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

import { addParagraph, asOneOlderPage, makeRecords, pageTitled, recordsImport, textOf } from "./support/importWorld.mjs";

const groups = (doc) => doc.getXmlFragment("blocks").toArray().filter((n) => n instanceof Y.XmlElement && n.nodeName === "blockGroup").length;
const sync = (a, b) => {
  Y.applyUpdate(a, Y.encodeStateAsUpdate(b));
  Y.applyUpdate(b, Y.encodeStateAsUpdate(a));
};

async function twoFirstImports() {
  const a = memorySink();
  const b = memorySink();
  a.sink.by = "mac-a";
  b.sink.by = "mac-b";
  await recordsImport(a, makeRecords());
  await recordsImport(b, makeRecords());
  return { a, b, ...asOneOlderPage(a, b, "Home") };
}

test("7: an edited second import copy still moves to its own page, keeping the edit, so no page keeps two groups", async () => {
  const { docA, docB } = await twoFirstImports();
  addParagraph(docA, "edited on A");
  addParagraph(docB, "edited on B");
  sync(docA, docB);
  assert.equal(groups(docA), 2);
  const moved = [...M.takeExtraCopies(docA, "mac-a"), ...M.takeExtraCopies(docB, "mac-b")];
  sync(docA, docB);
  assert.equal(groups(docA), 1, "one group on A");
  assert.equal(groups(docB), 1, "one group on B");
  assert.equal(moved.length, 1);
  const page = new Y.Doc();
  page.getXmlFragment("blocks").insert(0, moved.map((m) => m.copy));
  const kept = textOf(docA);
  const out = textOf(page);
  assert.ok(/edited on A/.test(kept + out) && /edited on B/.test(kept + out), "both edits survive, one in the page and one in the moved copy");
});

test("7: an extra group with no known owner is moved too, to the same page whichever Mac does it", async () => {
  const docA = new Y.Doc();
  const docB = new Y.Doc();
  for (const [doc, text] of [[docA, "first"], [docB, "second"]]) {
    const g = new Y.XmlElement("blockGroup");
    const box = new Y.XmlElement("blockContainer");
    const p = new Y.XmlElement("paragraph");
    p.insert(0, [new Y.XmlText(text)]);
    box.insert(0, [p]);
    g.insert(0, [box]);
    doc.getXmlFragment("blocks").insert(0, [g]);
  }
  sync(docA, docB);
  const fromA = M.takeExtraCopies(docA, "mac-a");
  const fromB = M.takeExtraCopies(docB, "mac-b");
  sync(docA, docB);
  assert.equal(groups(docA), 1);
  assert.equal(groups(docB), 1);
  assert.equal(fromA.length, 1);
  assert.equal(fromB.length, 1);
  assert.equal(fromA[0].key, fromB[0].key, "both Macs name the same group, so they make the same page");
});

function storeAt(dir, deviceId, extra = {}) {
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1"), deviceId, debounceMs: 2, rescanMs: 0, ...extra });
  return { files, store };
}
const DOC = "p-aaaaaaaaaaaa";

test("logs: a torn record header is waited on, and a repaired damaged log is read again in full", async () => {
  const { readFileSync, appendFileSync, writeFileSync } = await import("node:fs");
  const dir = mkdtempSync(join(tmpdir(), "notes-review11-log-"));
  const bob = storeAt(dir, "bobdevice01", { compactAt: 1e9 });
  await bob.store.open();
  const bobDoc = await bob.store.get(DOC);
  bobDoc.getXmlFragment("blocks").insert(0, [new Y.XmlText("one")]);
  await bob.store.whenIdle();
  const log = join(dir, "ws1", "docs", DOC, "bobdevice01.log");
  const clean = readFileSync(log);
  appendFileSync(log, Buffer.from([0xa5, 0x4e, 0x4c, 0x52, 0, 0]));
  const alice = storeAt(dir, "alicedevice1");
  await alice.store.open();
  await alice.store.get(DOC);
  assert.equal(await alice.store.rescan(), true);
  assert.notDeepEqual([...alice.store.waitingFor([DOC]), ...alice.store.damagedFor([DOC])], [], "a 6-byte torn header isn't a whole read");
  writeFileSync(log, clean);
  const big = new Uint8Array(1_500_000);
  for (let i = 0; i < big.length; i++) big[i] = (i * 7919) & 255;
  bobDoc.getMap("bulk").set("a", big);
  bobDoc.getXmlFragment("blocks").insert(1, [new Y.XmlText(" two")]);
  await bob.store.whenIdle();
  const good = readFileSync(log);
  const broken = Buffer.from(good);
  broken[clean.length + 40] ^= 0xff;
  writeFileSync(log, broken);
  const carol = storeAt(dir, "caroldevice1");
  await carol.store.open();
  const carolDoc = await carol.store.get(DOC);
  assert.equal(await carol.store.rescan(), true);
  assert.notDeepEqual(carol.store.damagedFor([DOC]), [], "a damaged middle record is reported");
  writeFileSync(log, good);
  assert.equal(await carol.store.rescan(), true);
  assert.deepEqual([...carol.store.waitingFor([DOC]), ...carol.store.damagedFor([DOC])], [], "once repaired, a rescan reads it whole and clears it");
  assert.match(carolDoc.getXmlFragment("blocks").toString(), /two/);
  writeFileSync(join(dir, "ws1", "docs", DOC, "davedevice01.log"), Buffer.from(M.LOG_HEADER).subarray(0, 6));
  assert.equal(await carol.store.rescan(), true);
  assert.notDeepEqual([...carol.store.waitingFor([DOC]), ...carol.store.damagedFor([DOC])], [], "a log whose own 6-byte header is cut short is waited on");
  for (const s of [alice, bob, carol]) {
    await s.store.close();
    s.files.detach();
  }
});

test("apple notes: a note that can't be read when its body is fetched isn't left as a blank page, and counts as skipped", async () => {
  const big = "x".repeat(13_000_000);
  let listing = true;
  const api = {
    folders: async () => [{ id: "f1", name: "Notes", account: "iCloud", parent: "", count: 2 }],
    notes: async (_folder, { offset }) => {
      const all = [{ id: "a", name: "Kept", created: 1, modified: 1, locked: false, body: "<div>kept body</div>" }, listing ? { id: "b", name: "Gone", created: 1, modified: 1, locked: false, body: `<div>${big}</div>` } : { id: "b", unread: true }];
      const page = all.slice(offset);
      if (offset + page.length >= all.length) listing = false;
      return { total: all.length, notes: page, next: null };
    },
  };
  const plan = await M.appleNotesPlan(api);
  const s = memorySink();
  const res = await M.writePlan(plan, s.sink, { title: "Apple Notes import", icon: "📥" }, () => {}, () => false, 1);
  const titles = model.allPages(s.tree).filter((p) => !p.deleted).map((p) => p.title);
  assert.ok(titles.includes("Kept"));
  assert.ok(!titles.includes("Gone"), "no blank page for the note that couldn't be read");
  assert.ok(res.skipped >= 1);
  assert.equal(res.complete, false);
});

import { block, recordsReader, u } from "./support/importWorld.mjs";

test("records: an attachment that fails to read keeps a placeholder with its name and marks the import incomplete", async () => {
  const key = "attachment:aaaaaaaa-0000-4000-8000-000000000001:pic.png";
  const r = makeRecords({ homeContent: [u(2), u(3), u(60)], extraBlocks: [block(u(3), "image", { properties: { source: [[key]], title: [["pic.png"]] } })] });
  r.files[key] = { path: "files/pic.png", name: "pic.png", size: 10 };
  const s = memorySink();
  const reader = { read: async () => Promise.reject(new Error("the file went away")), size: () => 10 };
  const res = await recordsImport(s, r, reader);
  const home = pageTitled(s.tree, "Home");
  const body = JSON.stringify(s.docs.get(home.id).getXmlFragment("blocks").toJSON());
  assert.doesNotMatch(body, /url=\\\\"\\\\"/, "no image with an empty address");
  assert.match(textOf(s.docs.get(home.id)), /\[pic\.png\]/, "its place is kept with its name");
  assert.equal(res.complete, false);
  assert.ok(res.skipped >= 1);
});

import { hex, zipImport } from "./support/importWorld.mjs";

test("a first zip import's landing page links to its top pages and reports no conflict", async () => {
  const s = memorySink();
  const res = await zipImport(s, { [`Home ${hex(u(1))}.md`]: "# Home\n\nbody\n", [`Other ${hex(u(2))}.md`]: "# Other\n\nmore\n" });
  const landing = s.docs.get(res.root);
  const links = JSON.stringify(landing.getXmlFragment("blocks").toJSON());
  for (const title of ["Home", "Other"]) assert.match(links, new RegExp(`pageId=\\\\"${pageTitled(s.tree, title).id}\\\\"`), `links to ${title}`);
  assert.equal(res.conflicts, 0, "its own landing page isn't a conflict");
  assert.equal(res.complete, true);
  const again = await zipImport(s, { [`Home ${hex(u(1))}.md`]: "# Home\n\nbody\n", [`Other ${hex(u(2))}.md`]: "# Other\n\nmore\n" });
  assert.equal(again.root, res.root);
  assert.equal(again.conflicts, 0);
  assert.equal(JSON.stringify(s.docs.get(res.root).getXmlFragment("blocks").toJSON()), links, "re-importing the same export keeps the landing page");
});
