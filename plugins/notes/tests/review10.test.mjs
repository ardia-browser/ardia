import { test, after } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load, until } from "./support/build.mjs";
import { addParagraph, block, hex, makeRecords, memorySink, pageTitled, recordsImport, textOf, u, zipImport } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;
const cleanups = [];
after(async () => {
  for (const fn of cleanups.reverse()) await fn().catch(() => undefined);
});

test("Apple Notes: unread entries are skipped, not made into empty pages, and paging by next keeps every note once", async () => {
  const note = (id, name) => ({ id, name, created: 1, modified: 1, locked: false, body: `<div>${name} body</div>` });
  const all = [note("a", "A"), { id: "b", unread: true }, note("c", "C"), note("d", "D"), note("e", "E")];
  const calls = [];
  const api = {
    folders: async () => [{ id: "f1", name: "Notes", account: "iCloud", parent: "", count: all.length }],
    notes: async (_folder, { offset, limit }) => {
      calls.push(offset);
      const page = all.slice(offset, offset + Math.min(limit, 2));
      return { total: all.length, notes: page, next: offset + page.length < all.length ? offset + page.length : null };
    },
  };
  const plan = await M.appleNotesPlan(api);
  const s = memorySink();
  const result = await M.writePlan(plan, s.sink, { title: "Apple Notes import", icon: "📥" }, () => {}, () => false, 1);
  const titles = model.allPages(s.tree).filter((p) => !["Apple Notes import", "Notes"].includes(p.title)).map((p) => p.title).sort();
  assert.deepEqual(titles, ["A", "C", "D", "E"], "each readable note once, no empty page for the unread one");
  assert.ok(result.skipped >= 1, "the unread note is counted as skipped");
  for (const p of model.allPages(s.tree).filter((p) => titles.includes(p.title))) assert.match(textOf(s.docs.get(p.id)), new RegExp(`${p.title} body`));
});

const DOC = "p-aaaaaaaaaaaa";
function storeAt(dir, deviceId, extra = {}) {
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1"), deviceId, debounceMs: 2, rescanMs: 0, ...extra });
  cleanups.push(() => store.close().finally(() => files.detach()));
  return { files, store };
}
const group = (doc, text) => {
  const g = new Y.XmlElement("blockGroup");
  const box = new Y.XmlElement("blockContainer");
  const p = new Y.XmlElement("paragraph");
  p.insert(0, [new Y.XmlText(text)]);
  box.insert(0, [p]);
  g.insert(0, [box]);
  doc.getXmlFragment("blocks").insert(0, [g]);
};

function importsWith({ target, storage = new Map(), appleNotes } = {}) {
  const store = { get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined), set: async (k, v) => void storage.set(k, structuredClone(v)) };
  const imports = new M.Imports({
    host: { files: M.nodeFiles({ data: mkdtempSync(join(tmpdir(), "notes-review10-i-")) }), folders: null, storage: store, appleNotes },
    now: () => 1,
    log: () => {},
    target: target ?? (async () => Promise.reject(new Error("the workspace didn't open"))),
    opened: () => {},
  });
  return { imports, storage };
}

test("recovery keeps the journal when the workspace can't open, and clears chunks left without a journal", async () => {
  const storage = new Map([["importRunning", { id: "abcdefabcdef", source: "notion", workspace: "ws0000000001", root: null, title: "Notion import", startedAt: 1, rootChunks: 1 }], ["importRunning.roots.0", ["aaaaaaaaaaaa"]], ["importRunning.chunks", 1]]);
  const { imports } = importsWith({ storage });
  await imports.recover();
  assert.ok(storage.get("importRunning"), "the journal stays for the next start");
  assert.deepEqual(storage.get("importRunning.roots.0"), ["aaaaaaaaaaaa"]);
  const orphans = new Map([["importRunning", null], ["importRunning.roots.0", ["aaaaaaaaaaaa"]], ["importRunning.roots.1", ["bbbbbbbbbbbb"]], ["importRunning.chunks", 2]]);
  const second = importsWith({ storage: orphans, target: async () => ({}) });
  await second.imports.recover();
  assert.equal(orphans.get("importRunning.roots.0"), null);
  assert.equal(orphans.get("importRunning.roots.1"), null);
});

test("two import starts at once: only one gets past the busy check", async () => {
  let release;
  const gate = new Promise((r) => (release = r));
  const appleNotes = { request: async () => (await gate, false), folders: async () => [], notes: async () => ({ total: 0, notes: [] }) };
  const { imports } = importsWith({ appleNotes, target: async () => ({}) });
  const first = imports.start("ws0000000001", "apple-notes", "app");
  const second = imports.start("ws0000000001", "apple-notes", "app");
  await assert.rejects(second, /already running/);
  release();
  assert.equal(await first, null);
});

test("a torn last record keeps a log unread, and a long clean reread from the start clears it", async () => {
  const { readFileSync, appendFileSync } = await import("node:fs");
  const dir = mkdtempSync(join(tmpdir(), "notes-review10-torn-"));
  const bob = storeAt(dir, "bobdevice01");
  await bob.store.open();
  const bobDoc = await bob.store.get(DOC);
  bobDoc.getXmlFragment("blocks").insert(0, [new Y.XmlText("words")]);
  await bob.store.whenIdle();
  const log = join(dir, "ws1", "docs", DOC, "bobdevice01.log");
  const full = readFileSync(log);
  const magic = Buffer.from([0xa5, 0x4e, 0x4c, 0x52]);
  const last = full.lastIndexOf(magic);
  appendFileSync(log, full.subarray(last, full.length - 3));
  const alice = storeAt(dir, "alicedevice1");
  await alice.store.open();
  await alice.store.get(DOC);
  assert.equal(await alice.store.rescan(), true);
  assert.notDeepEqual(alice.store.waitingFor([DOC]), [], "a torn tail isn't a whole read");
  writeFileSync(log, full);
  const big = new Uint8Array(1_500_000);
  for (let i = 0; i < big.length; i++) big[i] = (i * 7919) & 255;
  bobDoc.getMap("bulk").set("a", big);
  await bob.store.whenIdle();
  const again = storeAt(dir, "alicedevice2");
  await again.store.open();
  await again.store.get(DOC);
  assert.equal(await again.store.rescan(), true);
  assert.deepEqual(again.store.waitingFor([DOC]), [], "a clean multi-chunk read from the start clears it");
});

test("the attachment scan finds files on a page whose blocks were never opened", async () => {
  const live = new Y.Doc();
  const img = new Y.XmlElement("image");
  live.getXmlFragment("blocks").insert(0, [img]);
  img.setAttribute("url", `file:${"ef".repeat(32)}`);
  img.setAttribute("name", "cold.png");
  const cold = new Y.Doc();
  Y.applyUpdate(cold, Y.encodeStateAsUpdate(live));
  assert.equal(cold.share.get("blocks") instanceof Y.XmlFragment, false, "the page's blocks were never opened as a fragment");
  assert.deepEqual([...M.attachmentsOfDoc(cold).entries()], [["ef".repeat(32), "cold.png"]]);
  assert.equal(cold.share.get("blocks") instanceof Y.XmlFragment, false, "the scan leaves the page as it was");
});

test("a zip image that fails to read keeps a placeholder and marks the import incomplete, and so does the page cap", async () => {
  const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3]);
  const files = { [`Home ${hex(u(1))}.md`]: "# Home\n\n![](pic.png)\n", "pic.png": PNG };
  const z = memorySink();
  const res = await zipImport(z, files, { fail: (path) => path === "pic.png" });
  const home = pageTitled(z.tree, "Home");
  assert.match(textOf(z.docs.get(home.id)), /\[pic\.png\]/, "the image's place is kept with its name");
  assert.equal(res.complete, false, "the import says it isn't complete");
  assert.ok(res.skipped >= 1);
  const ok = await zipImport(memorySink(), files);
  assert.equal(ok.complete, true);

  const was = M.IMPORT_LIMITS.pages;
  M.IMPORT_LIMITS.pages = 2;
  try {
    const c = memorySink();
    const capped = await zipImport(c, { [`A ${hex(u(11))}.md`]: "# A\n", [`C ${hex(u(13))}.md`]: "# C\n", [`D ${hex(u(14))}.md`]: "# D\n" });
    assert.equal(capped.complete, false, "an export cut at the cap is incomplete");
  } finally {
    M.IMPORT_LIMITS.pages = was;
  }
});

test("a second first-import copy moves to its own page with one blockGroup, by the Mac that made it", async () => {
  const a = memorySink();
  const b = memorySink();
  b.sink.by = "mac-b";
  a.sink.by = "mac-a";
  await recordsImport(a, makeRecords());
  await recordsImport(b, makeRecords());
  const id = pageTitled(a.tree, "Home").id;
  const docA = a.docs.get(id);
  const docB = b.docs.get(id);
  Y.applyUpdate(docA, Y.encodeStateAsUpdate(docB));
  Y.applyUpdate(docB, Y.encodeStateAsUpdate(docA));
  assert.equal(docA.getXmlFragment("blocks").length, 2);
  const fromA = M.takeExtraCopies(docA, "mac-a");
  const fromB = M.takeExtraCopies(docB, "mac-b");
  const moved = [...fromA, ...fromB];
  assert.equal(moved.length, 1, "exactly one Mac moves its copy");
  Y.applyUpdate(docA, Y.encodeStateAsUpdate(docB));
  Y.applyUpdate(docB, Y.encodeStateAsUpdate(docA));
  assert.equal(docA.getXmlFragment("blocks").length, 1, "the page keeps a single blockGroup");
  const page = new Y.Doc();
  page.getXmlFragment("blocks").insert(0, moved.map((m) => m.copy));
  assert.equal(page.getXmlFragment("blocks").length, 1);
  assert.equal(page.getXmlFragment("blocks").get(0).nodeName, "blockGroup");
  assert.match(model.plainText(page.getXmlFragment("blocks")), /hello from notion/);
});
