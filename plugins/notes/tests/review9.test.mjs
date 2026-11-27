import { test, after } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load, until } from "./support/build.mjs";
import { addParagraph, block, hex, makeRecords, memorySink, pageTitled, recordsImport, textOf, u, zipImport } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;
const D = M.database;
const cleanups = [];
after(async () => {
  for (const fn of cleanups.reverse()) await fn().catch(() => undefined);
});

const sync = (a, b) => {
  Y.applyUpdate(a, Y.encodeStateAsUpdate(b));
  Y.applyUpdate(b, Y.encodeStateAsUpdate(a));
};

test("1: two first imports of one page keep every copy, so an offline edit to either survives", async () => {
  const a = memorySink();
  const b = memorySink();
  await recordsImport(a, makeRecords());
  await recordsImport(b, makeRecords());
  Y.applyUpdate(a.tree, Y.encodeStateAsUpdate(b.tree));
  const id = pageTitled(a.tree, "Home").id;
  const docA = a.docs.get(id);
  const docB = b.docs.get(id);
  Y.applyUpdate(docA, Y.encodeStateAsUpdate(docB));
  addParagraph(docB, "offline edit on this Mac");
  const fragment = docB.getXmlFragment("blocks");
  const lastGroup = fragment.get(fragment.length - 1);
  const centered = new Y.XmlElement("blockContainer");
  const para = new Y.XmlElement("paragraph");
  para.setAttribute("textAlignment", "center");
  centered.insert(0, [para]);
  lastGroup.insert(lastGroup.length, [centered]);
  sync(docA, docB);
  assert.match(textOf(docA), /offline edit on this Mac/, "the edit survives on the other Mac");
  assert.equal(JSON.stringify(docA.getXmlFragment("blocks").toJSON()), JSON.stringify(docB.getXmlFragment("blocks").toJSON()));
  assert.match(docA.getXmlFragment("blocks").toString(), /textAlignment="center"/, "a synced centered empty paragraph survives");
  assert.equal(M.importedCopies(docA), 2, "the page can say it was imported twice");
});

test("1: a single Mac's first import and A, empty, A still give one body", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  assert.equal(textOf(s.docs.get(home.id)).match(/hello from notion/g)?.length, 1);
  assert.equal(M.importedCopies(s.docs.get(home.id)), 1);
  await recordsImport(s, makeRecords({ homeContent: [u(60)] }));
  await recordsImport(s, makeRecords());
  assert.equal(textOf(s.docs.get(home.id)).match(/hello from notion/g)?.length, 1);
});

function notesWorld(options = {}) {
  const dir = mkdtempSync(join(tmpdir(), "notes-review9-"));
  const data = join(dir, "data");
  const zips = join(dir, "zips");
  mkdirSync(data, { recursive: true });
  mkdirSync(zips, { recursive: true });
  const storage = new Map();
  const failing = { set: options.failSet ?? (() => false) };
  let picked = null;
  const boot = () => {
    const files = M.nodeFiles({ data, pzip00000001: zips });
    const hub = M.pageHub();
    const notes = new M.Notes({
      files,
      folders: M.fakeFolders(files, join(dir, "shared")),
      storage: {
        get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined),
        set: async (k, v) => {
          if (failing.set(k, v)) throw new Error(`storage refused ${k}`);
          storage.set(k, structuredClone(v));
        },
      },
      setting: () => "",
      post: hub.post,
      openPage: async () => {},
      openUrl: async () => {},
      store: { debounceMs: 5, rescanMs: 0 },
      durableTimeoutMs: 3000,
      pickFiles: async () => (picked ? [picked] : []),
      log: () => {},
    });
    hub.attach(notes);
    cleanups.push(() => notes.stop().finally(() => files.detach()));
    return {
      files,
      notes,
      async start() {
        await notes.start();
        await until(() => notes.workspaces().every((w) => w.state === "ready"), 5000, "ready");
        await notes.whenIdle();
        return notes.workspaces()[0].id;
      },
      async importZip(ws, zip) {
        writeFileSync(join(zips, "Export.zip"), zip);
        picked = { id: "pzip00000001", name: "Export.zip", size: zip.length };
        return (await notes.call("importStart", { workspace: ws, source: "notion", pick: "file" })).job;
      },
      status: (job) => notes.call("importStatus", { job }),
      stop: () => notes.stop().finally(() => files.detach()),
    };
  };
  return { boot, storage, failing };
}

const terminal = (j) => j && ["done", "failed", "cancelled"].includes(j.state);
const exportZip = (from, to) => {
  const files = {};
  for (let i = from; i < to; i++) files[`Export-aaaaaaaa-0000-4000-8000-000000000001/Page ${i} ${(i + 1).toString(16).padStart(32, "0")}.md`] = [new TextEncoder().encode(`# Page ${i}\n\nbody ${i}\n`), { level: 1 }];
  return M.fflate.zipSync(files);
};
const finished = (n, job) =>
  until(async () => {
    const j = await n.status(job);
    return terminal(j) ? j : null;
  }, 20_000, "import ends");

test("2: an import whose recovery journal can't be saved fails before it makes any page", async () => {
  const w = notesWorld({ failSet: (k, v) => k.startsWith("importRunning") && !!v && (Array.isArray(v.roots) ? v.roots.length > 0 : Array.isArray(v)) });
  const n = w.boot();
  const ws = await n.start();
  const before = model.allPages(n.notes.treeOf(ws)).length;
  const end = await finished(n, await n.importZip(ws, exportZip(0, 3)));
  assert.equal(end.state, "failed");
  assert.match(end.error, /journal|recovery|couldn't save/i);
  assert.equal(model.allPages(n.notes.treeOf(ws)).length, before, "no page was made");
});

test("2: a recovery journal of more than 2,000 roots trashes every one of them", async () => {
  const w = notesWorld();
  const n = w.boot();
  const ws = await n.start();
  const tree = n.notes.treeOf(ws);
  const roots = [];
  tree.transact(() => {
    for (let i = 0; i < 2101; i++) roots.push(model.createPage(tree, { parent: "", kind: "page", title: `Root ${i}`, by: "x", now: 1 }));
  });
  await n.notes.whenIdle();
  const record = { id: "abcdefabcdef", source: "notion", workspace: ws, root: null, roots, title: "Notion import", startedAt: 1 };
  await n.stop();
  w.storage.set("importRunning", record);
  const again = w.boot();
  await again.start();
  await until(async () => (await again.status("abcdefabcdef"))?.state, 10_000, "recovered");
  const live = model.allPages(again.notes.treeOf(ws)).filter((p) => /^Root \d+$/.test(p.title) && !p.archivedAt);
  assert.equal(live.length, 0, `${live.length} roots stayed live`);
});

function storeAt(dir, deviceId, extra = {}) {
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1"), deviceId, debounceMs: 2, rescanMs: 0, ...extra });
  return { files, store };
}

test("3: a log whose records fail their check stays unread, through rescans, until a snapshot from that Mac covers it", async () => {
  const { readFileSync } = await import("node:fs");
  const dir = mkdtempSync(join(tmpdir(), "notes-review9-log-"));
  const DOC = "p-aaaaaaaaaaaa";
  const bob = storeAt(dir, "bobdevice01");
  await bob.store.open();
  (await bob.store.get(DOC)).getXmlFragment("blocks").insert(0, [new Y.XmlText("bob's words")]);
  await bob.store.whenIdle();
  await bob.store.close();
  bob.files.detach();
  const log = join(dir, "ws1", "docs", DOC, "bobdevice01.log");
  const bytes = readFileSync(log);
  bytes[bytes.length - 1] ^= 0xff;
  writeFileSync(log, bytes);
  const alice = storeAt(dir, "alicedevice1");
  await alice.store.open();
  const doc = await alice.store.get(DOC);
  assert.doesNotMatch(doc.getXmlFragment("blocks").toString(), /bob's words/);
  assert.notDeepEqual(alice.store.waitingFor([DOC]), [], "a damaged log isn't treated as read");
  assert.equal(await alice.store.rescan(), true);
  assert.notDeepEqual(alice.store.waitingFor([DOC]), [], "a rescan doesn't clear it");
  const again = storeAt(dir, "bobdevice01", { compactAt: 1 });
  await again.store.open();
  const bobDoc = await again.store.get(DOC);
  bobDoc.getXmlFragment("blocks").insert(0, [new Y.XmlText("bob again ")]);
  await again.store.whenIdle();
  assert.equal(await alice.store.rescan(), true);
  assert.match(doc.getXmlFragment("blocks").toString(), /bob again/);
  assert.deepEqual(alice.store.waitingFor([DOC]), [], "a snapshot from that Mac covers the log");
  await alice.store.close();
  await again.store.close();
  alice.files.detach();
  again.files.detach();
});

function shareDevice() {
  const dir = mkdtempSync(join(tmpdir(), "notes-review9-s-"));
  mkdirSync(join(dir, "data"), { recursive: true });
  mkdirSync(join(dir, "shared"), { recursive: true });
  const files = M.nodeFiles({ data: join(dir, "data") });
  const folders = M.fakeFolders(files, join(dir, "shared"), []);
  const storage = new Map();
  const hub = M.pageHub();
  const notes = new M.Notes({
    files,
    folders,
    storage: { get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined), set: async (k, v) => void storage.set(k, structuredClone(v)) },
    setting: () => "Alice",
    post: hub.post,
    openPage: async () => undefined,
    openUrl: async () => undefined,
    store: { debounceMs: 5, rescanMs: 0 },
    durableTimeoutMs: 3000,
    log: () => {},
  });
  hub.attach(notes);
  cleanups.push(() => notes.stop().finally(() => files.detach()));
  return { files, notes };
}

async function sharedPage(kind = "page") {
  const d = shareDevice();
  await d.notes.start();
  await until(() => d.notes.workspaces().every((w) => w.state === "ready"), 5000, "ready");
  const [home] = d.notes.workspaces();
  const { page } = await d.notes.call("createPage", { workspace: home.id, parent: "", kind, title: "Shared thing" });
  await d.notes.whenIdle();
  const { workspace: share } = await d.notes.call("sharePage", { workspace: home.id, page });
  return { ...d, home, page, share };
}

const FAKE = "cd".repeat(32);

test("4: a database file cell's attachment counts, so a missing one holds Stop sharing", async () => {
  const { notes, page, share } = await sharedPage();
  const tree = notes.treeOf(share.id);
  const row = model.createPage(tree, { parent: page, kind: "page", title: "Row", by: "x", props: { files: [{ ref: `file:${FAKE}`, name: "contract.pdf", type: "application/pdf" }] } });
  await notes.whenIdle();
  assert.ok(row);
  const res = await notes.call("stopSharingPage", { workspace: share.id });
  assert.equal(res.stopped, false, "the missing file in a file cell is noticed");
  assert.deepEqual(res.missing, ["contract.pdf"]);
});

test("4: an image whose URL was replaced brings its current file back when sharing stops", async () => {
  const { notes, home, page, share } = await sharedPage();
  const first = await notes.access().putFile(share.id, new TextEncoder().encode("first picture"), "a.png", "image/png");
  const second = await notes.access().putFile(share.id, new TextEncoder().encode("second picture"), "b.png", "image/png");
  const doc = await notes.spaceStore(share.id).get(`p-${page}`);
  const image = new Y.XmlElement("image");
  doc.transact(() => {
    const group = new Y.XmlElement("blockGroup");
    const box = new Y.XmlElement("blockContainer");
    box.setAttribute("id", "img1");
    box.insert(0, [image]);
    group.insert(0, [box]);
    doc.getXmlFragment("blocks").insert(0, [group]);
    image.setAttribute("url", first);
    image.setAttribute("name", "a.png");
  });
  doc.transact(() => {
    image.setAttribute("url", second);
    image.setAttribute("name", "b.png");
  });
  await notes.whenIdle();
  const res = await notes.call("stopSharingPage", { workspace: share.id });
  assert.equal(res.stopped, true);
  assert.ok(await notes.spaceStore(home.id).getFile(second.slice(5)), "the current image came back");
});

test("5: an attachment whose pieces are still in iCloud reads as downloading, not damaged", async () => {
  const dir = mkdtempSync(join(tmpdir(), "notes-review9-f-"));
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1", { callMax: 8192 }), deviceId: "alicedevice1", debounceMs: 2, rescanMs: 0 });
  await store.open();
  const big = new Uint8Array(30_000);
  for (let i = 0; i < big.length; i++) big[i] = (i * 31) & 255;
  const sha = await store.putFile(big, "bin");
  files.faults.read = (_root, path) => path.includes("/files/.chunks/") || path.startsWith("files/.chunks/") || path.includes(".chunks");
  assert.equal(await store.getFile(sha), null);
  const states = await store.fileStates([sha]);
  assert.equal(states.get(sha), "downloading");
  files.faults.read = undefined;
  assert.ok(await store.getFile(sha));
  await store.close();
  files.detach();
});

test("9: a zip page that fails to read makes the import incomplete, so nothing is trashed from it", async () => {
  const z = memorySink();
  const files = { [`Home ${hex(u(1))}.md`]: "# Home\n\nbody\n", [`Other ${hex(u(2))}.md`]: "# Other\n\nmore\n" };
  await zipImport(z, files);
  const other = pageTitled(z.tree, "Other");
  const without = { [`Home ${hex(u(1))}.md`]: files[`Home ${hex(u(1))}.md`] };
  await zipImport(z, without, { fail: (path) => path.startsWith("Home") });
  assert.equal(model.getPage(z.tree, other.id).archivedAt, 0, "a page missing from an export that didn't read whole stays");
});

test("9: an export with entries Notes refused is incomplete, so pages missing from it aren't trashed", async () => {
  const w = notesWorld();
  const n = w.boot();
  const ws = await n.start();
  assert.equal((await finished(n, await n.importZip(ws, exportZip(0, 3)))).state, "done");
  const files = {};
  for (let i = 0; i < 2; i++) files[`Export-aaaaaaaa-0000-4000-8000-000000000001/Page ${i} ${(i + 1).toString(16).padStart(32, "0")}.md`] = [new TextEncoder().encode(`# Page ${i}\n\nbody ${i}\n`), { level: 1 }];
  files["../escape.md"] = [new TextEncoder().encode("# nope"), { level: 1 }];
  const end = await finished(n, await n.importZip(ws, M.fflate.zipSync(files)));
  assert.equal(end.state, "done");
  assert.ok(end.skipped >= 1, "the refused entry is counted");
  const tree = n.notes.treeOf(ws);
  const page2 = model.allPages(tree).find((p) => p.title === "Page 2");
  assert.equal(page2.archivedAt, 0);
});

test("10: a page showing a synced block whose source a partial crawl didn't read keeps its body", async () => {
  const synced = (withSource) => {
    const r = makeRecords({ homeContent: [u(2), u(70), u(60)], extraBlocks: [block(u(70), "transclusion_reference", { format: { transclusion_reference_pointer: { id: u(71) } } }), ...(withSource ? [block(u(71), "transclusion_container", { content: [u(72)] }), block(u(72), "text", { properties: { title: [["synced words"]] } })] : [])] });
    return r;
  };
  const s = memorySink();
  await recordsImport(s, synced(true));
  const home = pageTitled(s.tree, "Home");
  assert.match(textOf(s.docs.get(home.id)), /synced words/);
  const partial = synced(false);
  partial.incomplete = { collections: [], blocks: [u(71)] };
  await recordsImport(s, partial);
  assert.match(textOf(s.docs.get(home.id)), /synced words/, "the synced block isn't cleared");
});
