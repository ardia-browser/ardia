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

const D = M.database;
const review = (s) => M.listReview(s.tree);
const host = (s) => ({ tree: s.tree, by: "tester", now: 1_900_000_000_000, doc: async (page) => s.docs.get(page) ?? s.sink.newDoc(page), newDoc: (page) => s.sink.newDoc(page) });
const resolve = async (s, choice, filter = () => true) => {
  for (const item of review(s).filter(filter)) await M.resolveReview(host(s), item.id, choice);
};
const topGroupId = (doc) => {
  const id = doc.getXmlFragment("blocks").get(0)?._item?.id;
  return id ? `${id.client}:${id.clock}` : "";
};
const renamed = (title, body) => {
  const r = makeRecords({ body });
  r.blocks[u(1)].value.value.properties.title = [[title]];
  return r;
};

test("re-import: new in Notion is added, changed in Notion and untouched here is updated", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords({ rows: [u(301)] }));
  const home = pageTitled(s.tree, "Home");
  const res = await recordsImport(s, makeRecords({ body: "Notion's new words", rows: [u(301), u(302)] }));
  assert.match(textOf(s.docs.get(home.id)), /Notion's new words/);
  assert.ok(pageTitled(s.tree, "Row 302"), "a row new in Notion arrives");
  assert.equal(res.conflicts, 0);
  assert.deepEqual(review(s), []);
});

test("re-import: changed only here is left alone, with nothing to review", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  addParagraph(s.docs.get(home.id), "mine only");
  const res = await recordsImport(s, makeRecords());
  assert.match(textOf(s.docs.get(home.id)), /mine only/);
  assert.equal(res.conflicts, 0);
  assert.deepEqual(review(s), []);
});

test("re-import: changed in both places changes nothing and records one conflict, without rebuilding the edited body", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  const doc = s.docs.get(home.id);
  addParagraph(doc, "mine");
  s.tree.transact(() => s.tree.getMap("pages").get(home.id).set("title", "Home, mine"));
  const group = topGroupId(doc);
  const before = JSON.stringify(doc.getXmlFragment("blocks").toJSON());
  const res = await recordsImport(s, renamed("Home, Notion", "Notion's words"));
  assert.equal(res.conflicts, 1);
  assert.equal(JSON.stringify(doc.getXmlFragment("blocks").toJSON()), before, "the body is untouched");
  assert.equal(topGroupId(doc), group, "the Yjs group isn't rebuilt");
  assert.equal(model.getPage(s.tree, home.id).title, "Home, mine");
  assert.deepEqual(review(s).map((i) => [i.kind, i.page]), [["page", home.id]]);
  await recordsImport(s, renamed("Home, Notion", "Notion's words"));
  assert.equal(review(s).length, 1, "still one item, not two");
});

async function conflicted() {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  addParagraph(s.docs.get(home.id), "mine");
  await recordsImport(s, renamed("Home, Notion", "Notion's words"));
  return { s, home };
}

test("review: Keep mine keeps the page and the next import is quiet while Notion stays the same", async () => {
  const { s, home } = await conflicted();
  await resolve(s, "mine");
  assert.match(textOf(s.docs.get(home.id)), /mine/);
  assert.deepEqual(review(s), []);
  const res = await recordsImport(s, renamed("Home, Notion", "Notion's words"));
  assert.equal(res.conflicts, 0);
  assert.match(textOf(s.docs.get(home.id)), /mine/);
});

test("review: Use Notion's replaces the page only when chosen, and the replaced version stays in the Trash", async () => {
  const { s, home } = await conflicted();
  assert.match(textOf(s.docs.get(home.id)), /mine/, "nothing changes before the choice");
  await resolve(s, "notion");
  const now = model.getPage(s.tree, home.id);
  assert.equal(now.title, "Home, Notion");
  assert.match(textOf(s.docs.get(home.id)), /Notion's words/);
  assert.doesNotMatch(textOf(s.docs.get(home.id)), /mine/);
  const kept = model.allPages(s.tree).find((p) => p.title === "Home (before Notion's version)");
  assert.ok(kept && kept.archivedAt > 0, "the old version waits in the Trash");
  assert.match(textOf(s.docs.get(kept.id)), /mine/);
});

test("review: Keep both puts Notion's version beside the page", async () => {
  const { s, home } = await conflicted();
  await resolve(s, "both");
  assert.match(textOf(s.docs.get(home.id)), /mine/);
  const copy = pageTitled(s.tree, "Home, Notion (Notion)");
  assert.equal(copy.parent, model.getPage(s.tree, home.id).parent);
  assert.match(textOf(s.docs.get(copy.id)), /Notion's words/);
  assert.deepEqual(review(s), []);
});

test("review: apply to all resolves every conflict in one go", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords({ rows: [u(301), u(302)] }));
  for (const t of ["Row 301", "Row 302"]) s.tree.transact(() => s.tree.getMap("pages").get(pageTitled(s.tree, t).id).set("icon", "✏️"));
  const changed = makeRecords({ rows: [u(301), u(302)] });
  for (const id of [u(301), u(302)]) changed.blocks[id].value.value.properties.title = [[`Row ${id.slice(-3)}, Notion`]];
  await recordsImport(s, changed);
  assert.equal(review(s).length, 2);
  const res = await Promise.all(review(s).map((i) => M.resolveReview(host(s), i.id, "notion")));
  assert.deepEqual(res, ["notion", "notion"]);
  assert.deepEqual(review(s), []);
  assert.ok(pageTitled(s.tree, "Row 301, Notion") && pageTitled(s.tree, "Row 302, Notion"));
});

test("removed in Notion: never trashed by itself; Keep stops asking, Move to Trash trashes only that page", async () => {
  const child = block(u(36), "page", { parent_table: "block", parent_id: u(1), properties: { title: [["Child"]] }, content: [u(37)] });
  const grandchild = block(u(37), "page", { parent_table: "block", parent_id: u(36), properties: { title: [["Grandchild"]] } });
  const s = memorySink();
  await recordsImport(s, makeRecords({ homeContent: [u(2), u(60), u(36)], extraBlocks: [child, grandchild] }));
  const kid = pageTitled(s.tree, "Child");
  const grand = pageTitled(s.tree, "Grandchild");
  const res = await recordsImport(s, makeRecords({ homeContent: [u(2), u(60), u(36)], extraBlocks: [child] }));
  assert.equal(res.removed, 1);
  assert.equal(model.getPage(s.tree, grand.id).archivedAt, 0, "not trashed by the import");
  await resolve(s, "keep");
  await recordsImport(s, makeRecords({ homeContent: [u(2), u(60), u(36)], extraBlocks: [child] }));
  assert.deepEqual(review(s), [], "a kept page isn't asked about again");

  const t = memorySink();
  await recordsImport(t, makeRecords({ homeContent: [u(2), u(60), u(36)], extraBlocks: [child, grandchild] }));
  const tkid = pageTitled(t.tree, "Child");
  const tgrand = pageTitled(t.tree, "Grandchild");
  await recordsImport(t, makeRecords({ homeContent: [u(2), u(60)] }));
  const removed = review(t).find((i) => i.page === tkid.id);
  await M.resolveReview(host(t), removed.id, "trash");
  assert.ok(model.getPage(t.tree, tkid.id).archivedAt > 0);
  assert.equal(model.getPage(t.tree, tgrand.id).archivedAt, 0, "its child isn't trashed with it");
  assert.equal(model.isArchivedDeep(t.tree, tgrand.id), false, "and stays visible, moved up");
  assert.ok(kid && grand);
});

const withColumns = (schema, rows = [u(301)]) => {
  const r = makeRecords({ rows });
  Object.assign(r.collections[u(100)].value.value.schema, schema);
  return r;
};
const dbDoc = (s) => s.docs.get(pageTitled(s.tree, "Tasks").id);
const STATUS = { stat: { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }] } };

test("databases: new columns arrive, none is deleted, local options aren't overwritten, a column changed in both is a conflict", async () => {
  const s = memorySink();
  await recordsImport(s, withColumns(STATUS));
  const doc = dbDoc(s);
  const status = D.readSchema(doc).find((p) => p.name === "Status");
  await recordsImport(s, withColumns({ ...STATUS, prio: { name: "Priority", type: "text" } }));
  assert.ok(D.readSchema(doc).some((p) => p.name === "Priority"), "a new column arrives");
  await recordsImport(s, withColumns({}));
  assert.ok(D.readSchema(doc).some((p) => p.id === status.id), "a column Notion dropped stays");
  D.addOption(doc, status.id, "Mine", { color: "red" });
  const mine = D.readSchema(doc).find((p) => p.id === status.id).options.map((o) => o.name);
  const res = await recordsImport(s, withColumns({ stat: { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }, { id: "o9", value: "Notion only", color: "blue" }] } }));
  assert.deepEqual(D.readSchema(doc).find((p) => p.id === status.id).options.map((o) => o.name), mine, "local options are left alone");
  assert.equal(res.conflicts, 1);
  const item = review(s).find((i) => i.kind === "column");
  assert.equal(item.column, status.id);
  await M.resolveReview(host(s), item.id, "both");
  assert.ok(D.readSchema(doc).some((p) => p.name === "Status (Notion)"), "Keep both adds Notion's column beside it");
});

test("databases: rows are matched by their Notion id, never by title", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords({ rows: [u(301), u(302)] }));
  const one = pageTitled(s.tree, "Row 301");
  const swapped = makeRecords({ rows: [u(301), u(302)] });
  swapped.blocks[u(301)].value.value.properties.title = [["Row 302"]];
  swapped.blocks[u(302)].value.value.properties.title = [["Row 301"]];
  await recordsImport(s, swapped);
  assert.equal(model.getPage(s.tree, one.id).title, "Row 302", "the same row takes its new title");
});

test("an offline edit on another Mac survives a re-import that replaced the page: the store hands it over before applying the change", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  const docA = s.docs.get(home.id);
  const docB = new Y.Doc();
  Y.applyUpdate(docB, Y.encodeStateAsUpdate(docA));
  addParagraph(docB, "offline on the other Mac");
  const before = Y.encodeStateVector(docA);
  await recordsImport(s, makeRecords({ body: "Notion moved on" }));
  const change = Y.encodeStateAsUpdate(docA, Y.encodeStateVector(docB));
  assert.equal(M.removesTopGroup(docB, [change]), true, "the other Mac sees the import replace a group it may have edited");
  const saved = Y.encodeStateAsUpdate(docB);
  Y.applyUpdate(docB, change);
  const restored = new Y.Doc();
  Y.applyUpdate(restored, saved);
  assert.match(textOf(restored), /offline on the other Mac/, "the version saved before the change still holds the offline edit");
  assert.ok(before);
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

test("the store shows a page with an offline edit to Notes before applying a remote change that replaces its body", async () => {
  const dir = mkdtempSync(join(tmpdir(), "notes-review10-off-"));
  const a = storeAt(dir, "macaaaaaaa1");
  await a.store.open();
  const docA = await a.store.get(DOC);
  group(docA, "imported body");
  await a.store.whenIdle();
  const seen = [];
  const b = storeAt(dir, "macbbbbbbb1", { beforeRemote: (name, doc, updates) => seen.push({ name, text: model.plainText(doc.getXmlFragment("blocks")), replaces: M.removesTopGroup(doc, updates) }) });
  await b.store.open();
  const docB = await b.store.get(DOC);
  docB.getXmlFragment("blocks").get(0).insert(1, [(() => {
    const box = new Y.XmlElement("blockContainer");
    const p = new Y.XmlElement("paragraph");
    p.insert(0, [new Y.XmlText("offline edit")]);
    box.insert(0, [p]);
    return box;
  })()]);
  docA.transact(() => docA.getXmlFragment("blocks").delete(0, 1));
  group(docA, "Notion's new body");
  await a.store.whenIdle();
  seen.length = 0;
  assert.equal(await b.store.rescan(), true);
  const hit = seen.find((x) => x.replaces);
  assert.ok(hit, "the replacing change is announced");
  assert.match(hit.text, /offline edit/, "while the doc still holds the offline edit, so it can be saved to history");
});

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

test("a zip image that fails to read leaves the existing image, and an export at the page cap lists nothing as removed", async () => {
  const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3]);
  const files = { [`Home ${hex(u(1))}.md`]: "# Home\n\n![](pic.png)\n", "pic.png": PNG, [`Other ${hex(u(2))}.md`]: "# Other\n\nx\n" };
  const z = memorySink();
  await zipImport(z, files);
  const home = pageTitled(z.tree, "Home");
  const before = JSON.stringify(z.docs.get(home.id).getXmlFragment("blocks").toJSON());
  assert.match(before, /file:[0-9a-f]{64}/);
  await zipImport(z, { ...files, [`Home ${hex(u(1))}.md`]: "# Home\n\n![](pic.png)\n\nNotion added this\n" }, { fail: (path) => path === "pic.png" });
  assert.equal(JSON.stringify(z.docs.get(home.id).getXmlFragment("blocks").toJSON()), before, "the page keeps its image");

  const was = M.IMPORT_LIMITS.pages;
  M.IMPORT_LIMITS.pages = 2;
  try {
    const c = memorySink();
    await zipImport(c, { [`A ${hex(u(11))}.md`]: "# A\n", [`B ${hex(u(12))}.md`]: "# B\n" });
    await zipImport(c, { [`A ${hex(u(11))}.md`]: "# A\n", [`C ${hex(u(13))}.md`]: "# C\n", [`D ${hex(u(14))}.md`]: "# D\n" });
    assert.deepEqual(review(c).filter((i) => i.kind === "removed"), [], "an export cut at the cap isn't complete enough to say what's gone");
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
  page.getXmlFragment("blocks").insert(0, moved);
  assert.equal(page.getXmlFragment("blocks").length, 1);
  assert.equal(page.getXmlFragment("blocks").get(0).nodeName, "blockGroup");
  assert.match(model.plainText(page.getXmlFragment("blocks")), /hello from notion/);
});
