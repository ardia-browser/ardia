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
  assert.notDeepEqual([...alice.store.waitingFor([DOC]), ...alice.store.damagedFor([DOC])], [], "a damaged log isn't treated as read");
  assert.notDeepEqual(alice.store.damagedFor([DOC]), [], "and it's reported as damaged, so Stop sharing can offer to stop anyway");
  assert.equal(await alice.store.rescan(), true);
  assert.notDeepEqual([...alice.store.waitingFor([DOC]), ...alice.store.damagedFor([DOC])], [], "a rescan doesn't clear it");
  const again = storeAt(dir, "bobdevice01", { compactAt: 1 });
  await again.store.open();
  const bobDoc = await again.store.get(DOC);
  bobDoc.getXmlFragment("blocks").insert(0, [new Y.XmlText("bob again ")]);
  await again.store.whenIdle();
  assert.equal(await alice.store.rescan(), true);
  assert.match(doc.getXmlFragment("blocks").toString(), /bob again/);
  assert.deepEqual([...alice.store.waitingFor([DOC]), ...alice.store.damagedFor([DOC])], [], "a snapshot from that Mac covers the log");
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

const withSchema = (extra = {}, rows = [u(301), u(302)], rowProps = {}) => {
  const r = makeRecords({ rows });
  Object.assign(r.collections[u(100)].value.value.schema, { stat: { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }, { id: "o2", value: "Done", color: "green" }] } }, extra);
  for (const id of rows) Object.assign(r.blocks[id].value.value.properties, { stat: [["Todo"]] }, rowProps[id] ?? {});
  return r;
};
const dbOf = (s) => s.docs.get(pageTitled(s.tree, "Tasks").id);

test("6: a records re-import adds columns, views and row values that are new in Notion", async () => {
  const s = memorySink();
  await recordsImport(s, withSchema());
  await recordsImport(s, withSchema());
  const later = withSchema({ prio: { name: "Priority", type: "text" } }, [u(301), u(302)], { [u(301)]: { prio: [["High"]] } });
  later.views[u(201)] = { value: { value: { id: u(201), alive: true, type: "board", name: "By status", format: { board_columns_by: { type: "select", property: "stat" } } }, role: "editor" } };
  later.blocks[u(60)].value.value.view_ids = [u(200), u(201)];
  const res = await recordsImport(s, later);
  const doc = dbOf(s);
  const prio = D.readSchema(doc).find((p) => p.name === "Priority");
  assert.ok(prio, "the new column is added");
  assert.ok(D.readViews(doc).some((v) => v.name === "By status"), "the new view is added");
  const row = pageTitled(s.tree, "Row 301");
  assert.equal(model.getPage(s.tree, row.id).props[prio.id], "High", "the new value lands on the existing row");
  assert.equal(res.conflicts, 0);
  const mine = D.readSchema(doc).find((p) => p.name === "Priority").id;
  D.deleteProperty(doc, mine);
  await recordsImport(s, later);
  assert.ok(!D.readSchema(doc).some((p) => p.id === mine), "a column deleted here stays deleted");
});

test("7: zip and records columns are matched once, by a unique compatible column, and a local rename survives", async () => {
  const csv = (header, row) => ({ [`Tasks ${hex(u(60))}.csv`]: `${header}\n${row}\n` });
  const s = memorySink();
  await zipImport(s, csv("Name,Notes,Status", "Row 301,hello,maybe"));
  const doc = dbOf(s);
  const notesCol = D.readSchema(doc).find((p) => p.name === "Notes");
  await recordsImport(s, withSchema({ notes: { name: "Notes", type: "text" } }, [u(301)], { [u(301)]: { notes: [["hello"]] } }));
  const after = D.readSchema(doc);
  assert.equal(after.filter((p) => p.name === "Notes").length, 1, "a unique, compatible column is adopted");
  assert.ok(after.some((p) => p.id === notesCol.id), "the adopted column keeps its id");
  D.renameProperty(doc, notesCol.id, "My notes");
  await recordsImport(s, withSchema({ notes: { name: "Notes", type: "text" } }, [u(301)], { [u(301)]: { notes: [["hello"]] } }));
  assert.equal(D.readSchema(doc).find((p) => p.id === notesCol.id).name, "My notes", "a records re-import keeps the local rename");
  await zipImport(s, csv("Name,Notes,Status", "Row 301,hello,maybe"));
  assert.equal(D.readSchema(doc).find((p) => p.id === notesCol.id).name, "My notes", "a zip re-import keeps it too");

  const t = memorySink();
  await zipImport(t, csv("Name,Score,Status", "Row 301,abc,maybe"));
  const zipCols = D.readSchema(dbOf(t));
  const zipScore = zipCols.find((p) => p.name === "Score");
  const zipStatus = zipCols.find((p) => p.name === "Status");
  await recordsImport(t, withSchema({ score: { name: "Score", type: "number" } }, [u(301)], { [u(301)]: { score: [["7"]] } }));
  const cols = D.readSchema(dbOf(t));
  assert.equal(cols.filter((p) => p.name === "Score").length, 2, "a column of another type isn't taken over");
  assert.ok(cols.some((p) => p.id === zipScore.id && p.type === zipScore.type));
  assert.ok(cols.some((p) => p.id === zipStatus.id), "a select whose options don't match stays, beside Notion's");
  const row = model.allPages(t.tree).find((p) => p.title === "Row 301" && !p.archivedAt);
  assert.equal(row.props[zipScore.id], "abc", "the zip's value isn't lost");
});

const TABLE = `Tasks ${hex(u(60))}.csv`;
const table = (lines) => ({ [TABLE]: `Name,Note\n${lines.join("\n")}\n` });
const rowsOf = (s) => model.allPages(s.tree).filter((p) => !p.deleted && !p.archivedAt && model.getPage(s.tree, p.parent)?.kind === "database");

test("8: a row from before stable row keys is never matched by its title: it stays, and is listed as removed", async () => {
  const s = memorySink();
  await zipImport(s, table(["Apples,red", "Bread,brown"]));
  const db = pageTitled(s.tree, "Tasks");
  const bread = pageTitled(s.tree, "Bread");
  const legacy = M.syncedId("ws0000000001", `${hex(u(60))}:row1`);
  const pages = s.tree.getMap("pages");
  s.tree.transact(() => {
    const old = pages.get(bread.id).toJSON();
    const entry = new Y.Map();
    for (const [k, v] of Object.entries(old)) if (k !== "props" && k !== "imported") entry.set(k, v);
    entry.set("props", new Y.Map());
    entry.set("title", "Bread");
    pages.set(legacy, entry);
    pages.get(bread.id).set("deleted", true);
    const imports = s.tree.getMap("imports");
    for (const [key, rec] of imports) rec.set("pages", [...rec.get("pages"), legacy]);
  });
  s.tree.transact(() => pages.get(legacy).set("icon", "🥖"));
  await zipImport(s, table(["Bread,brown", "Apples,red"]));
  assert.equal(model.getPage(s.tree, legacy).archivedAt, 0, "the legacy row isn't trashed");
  assert.equal(model.getPage(s.tree, legacy).icon, "🥖", "its local edit stays");
  assert.ok(s.tree.getMap("importReview").has(`removed:${legacy}`), "the unmatched legacy row is listed for review");
  assert.equal(rowsOf(s).filter((p) => p.title === "Bread").length, 2, "Notion's Bread arrives as its own row");
  assert.ok(db);
});

test("8: a second row with the same title doesn't move the first row's identity, and an edited ambiguous row is never trashed", async () => {
  const s = memorySink();
  await zipImport(s, table(["Apples,red", "Bread,brown"]));
  const bread = pageTitled(s.tree, "Bread");
  s.tree.transact(() => s.tree.getMap("pages").get(bread.id).set("icon", "🍞"));
  const breadDoc = s.docs.get(bread.id) ?? s.sink.newDoc(bread.id);
  if (!breadDoc.getXmlFragment("blocks").length) breadDoc.getXmlFragment("blocks").insert(0, [new Y.XmlElement("blockGroup")]);
  addParagraph(breadDoc, "my bread notes");
  await zipImport(s, table(["Apples,red", "Bread,brown", "Bread,white"]));
  const breads = rowsOf(s).filter((p) => p.title === "Bread");
  assert.equal(breads.length, 2);
  assert.ok(breads.some((p) => p.id === bread.id), "the first Bread keeps its page");
  assert.equal(model.getPage(s.tree, bread.id).icon, "🍞");

  await zipImport(s, table(["Apples,red", "Bread,rye", "Bread,spelt"]));
  assert.equal(model.getPage(s.tree, bread.id).archivedAt, 0, "an edited row whose identity is now ambiguous stays");
  assert.match(textOf(s.docs.get(bread.id)), /my bread notes/);
});
