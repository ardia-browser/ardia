import { test, after } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load, until } from "./support/build.mjs";
import { block, makeRecords, memorySink, merge, pageTitled, recordsImport, textOf, u, zipImport, hex, addParagraph, asOneOlderPage } from "./support/importWorld.mjs";

const syncDocs = (x, y) => {
  M.Y.applyUpdate(x, M.Y.encodeStateAsUpdate(y));
  M.Y.applyUpdate(y, M.Y.encodeStateAsUpdate(x));
};

const M = await load();
const { Y, model } = M;
const DOC = "p-aaaaaaaaaaaa";
const cleanups = [];
after(async () => {
  for (const fn of cleanups.reverse()) await fn().catch(() => undefined);
});

function storeAt(dir, deviceId) {
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1", { callMax: 8192 }), deviceId, debounceMs: 2, rescanMs: 0, compactAt: 1 });
  return { files, store };
}

const bigText = (seed) => Array.from({ length: 3000 }, (_, i) => `${seed}${(i * 7919) % 1000}`).join(" ");

test("4: a snapshot whose pointer reads but whose piece is still in iCloud stays unread until it's read whole", async () => {
  const dir = mkdtempSync(join(tmpdir(), "notes-review8-"));
  const bob = storeAt(dir, "bobdevice01");
  await bob.store.open();
  const bobDoc = await bob.store.get(DOC);
  bobDoc.getXmlFragment("blocks").insert(0, [new Y.XmlText(bigText("first"))]);
  await bob.store.whenIdle();
  const alice = storeAt(dir, "alicedevice1");
  await alice.store.open();
  const aliceDoc = await alice.store.get(DOC);
  assert.match(aliceDoc.getXmlFragment("blocks").toString(), /first/);
  bobDoc.getXmlFragment("blocks").insert(1, [new Y.XmlText(` second ${bigText("second")}`)]);
  await bob.store.whenIdle();
  alice.files.faults.read = (_root, path) => path.includes(".chunks-bobdevice01/");
  assert.equal(await alice.store.rescan(), true);
  assert.doesNotMatch(aliceDoc.getXmlFragment("blocks").toString(), /second/);
  assert.notDeepEqual(alice.store.waitingFor([DOC]), [], "the half-read snapshot is still waited on");
  assert.equal(await alice.store.rescan(), true);
  assert.notDeepEqual(alice.store.waitingFor([DOC]), [], "a second rescan doesn't forget it");
  alice.files.faults.read = undefined;
  assert.equal(await alice.store.rescan(), true);
  assert.match(aliceDoc.getXmlFragment("blocks").toString(), /second/);
  assert.deepEqual(alice.store.waitingFor([DOC]), []);
  alice.files.faults.list = () => true;
  assert.equal(await alice.store.rescan(), false, "a failed listing isn't a successful rescan");
  await alice.store.close();
  await bob.store.close();
  alice.files.detach();
  bob.files.detach();
});

function clearBody(doc) {
  const fragment = doc.getXmlFragment("blocks");
  doc.transact(() => fragment.delete(0, fragment.length));
}

const boldOrLiteral = (bold) => makeRecords({ homeContent: [u(5), u(60)], extraBlocks: [block(u(5), "text", { properties: { title: bold ? [["x", [["b"]]]] : [["<bold>x</bold>"]] } })] });

test("3: two Macs importing different first versions whose text looks alike converge to the same document", async () => {
  const a = memorySink();
  const b = memorySink();
  await recordsImport(a, boldOrLiteral(true));
  await recordsImport(b, boldOrLiteral(false));
  const { docA, docB } = asOneOlderPage(a, b, "Home");
  syncDocs(docA, docB);
  assert.equal(JSON.stringify(docA.getXmlFragment("blocks").toJSON()), JSON.stringify(docB.getXmlFragment("blocks").toJSON()));
});

test("3: two Macs importing the same first version at once keep both copies, edited or not, and converge", async () => {
  const a = memorySink();
  const b = memorySink();
  await recordsImport(a, makeRecords());
  await recordsImport(b, makeRecords());
  const one = asOneOlderPage(a, b, "Home");
  addParagraph(one.docB, "edited before the merge");
  syncDocs(one.docA, one.docB);
  const text = textOf(one.docA);
  assert.match(text, /edited before the merge/);
  assert.equal(text.match(/hello from notion/g)?.length, 2, "an edited copy isn't treated as a duplicate");

  const c = memorySink();
  const d = memorySink();
  await recordsImport(c, makeRecords());
  await recordsImport(d, makeRecords());
  const two = asOneOlderPage(c, d, "Home");
  syncDocs(two.docA, two.docB);
  const merged = two.docA;
  assert.equal(textOf(merged).match(/hello from notion/g)?.length, 2, "both copies stay for the person to remove");
  assert.equal(M.importedCopies(merged), 2);
});

test("12: built-in Notion asset paths take no percent escapes at all, and signed queries stay as they are", () => {
  const origin = "https://www.notion.so";
  assert.equal(M.assetUrl("/icons/%41bc.svg", origin), null);
  assert.equal(M.assetUrl("/images/page-cover/a%20b.png", origin), null);
  assert.equal(M.downloadable("https://www.notion.so/icons/%41bc.svg", origin), false);
  assert.equal(M.assetUrl("/images/page-cover/solid_blue.png?w=1%2C2", origin), "https://www.notion.so/images/page-cover/solid_blue.png?w=1%2C2");
  assert.equal(M.downloadable("https://file.notion.so/f/f/s/x/pic.png?X-Amz-Credential=AK%2F2026%2Fus&sig=a%2Bb", origin), true);
});

test("13: an ordinary zip read refuses an entry that inflates past its declared size, even with a CRC of the cut bytes", async () => {
  const data = new TextEncoder().encode("abcdefghij".repeat(200));
  const zip = M.fflate.zipSync({ "a.txt": [data, { level: 6 }] });
  let dir = -1;
  for (let i = zip.length - 22; i >= 0; i--) if (zip[i] === 0x50 && zip[i + 1] === 0x4b && zip[i + 2] === 0x05 && zip[i + 3] === 0x06) {
    dir = zip[i + 16] | (zip[i + 17] << 8) | (zip[i + 18] << 16) | (zip[i + 19] << 24);
    break;
  }
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
  const cut = data.subarray(0, 100);
  view.setUint32(dir + 16, M.bytes.crc32(cut), true);
  view.setUint32(dir + 24, cut.length, true);
  const reader = await M.ZipReader.open({ size: zip.length, read: async (o, l) => zip.subarray(o, Math.min(zip.length, o + l)) });
  await assert.rejects(reader.read(reader.entries[0], 1 << 20), /more than the zip says|isn't the size/);
});

test("9: each zip import journals its own root before it appears in the tree", async () => {
  const z = memorySink();
  const one = { [`Home ${hex(u(1))}.md`]: "# Home\n\nbody\n" };
  const seen = [];
  const journal = async (ids) => {
    for (const id of ids) seen.push({ id, present: z.tree.getMap("pages").has(id) });
  };
  const plan = await M.planFor("notion", { files: Object.keys(one).map((path) => ({ path, size: 10 })), read: async (p) => new TextEncoder().encode(one[p]) });
  const first = await M.writePlan(plan, z.sink, { title: "Notion import", icon: "📥" }, () => {}, () => false, 1, { sync: { workspace: "ws0000000001", candidates: M.readImports(z.tree) }, journal });
  M.recordImport(z.tree, { id: first.recordId, source: "notion", at: 1, roots: [first.root], pages: first.pageIds, by: "tester", files: first.files });
  assert.deepEqual(seen, [{ id: first.root, present: false }]);
  seen.length = 0;
  const two = { ...one, [`Fresh ${hex(u(2))}.md`]: "# Fresh\n\nnew\n" };
  const plan2 = await M.planFor("notion", { files: Object.keys(two).map((path) => ({ path, size: 10 })), read: async (p) => new TextEncoder().encode(two[p]) });
  let checks = 0;
  await assert.rejects(M.writePlan(plan2, z.sink, { title: "Notion import", icon: "📥" }, () => {}, () => ++checks > 2, 2, { sync: { workspace: "ws0000000001", candidates: M.readImports(z.tree) }, journal }));
  assert.equal(seen.length, 1, "the second import's own root is journaled");
  assert.equal(seen[0].present, false, "before it exists");
  assert.notEqual(seen[0].id, first.root);
});

test("9: flushDurable's deadline counts from the start, not from when its writes finish", async () => {
  const dir = mkdtempSync(join(tmpdir(), "notes-review8-"));
  const files = M.nodeFiles({ data: dir });
  const store = new M.WorkspaceStore({ fs: M.ardiaFileStore(files, "data", "ws1"), deviceId: "slowdevice1", debounceMs: 2, rescanMs: 0 });
  await store.open();
  const doc = store.create(DOC);
  files.faults.delay = (_root, path) => (path.includes(DOC) ? 3000 : 0);
  doc.getXmlFragment("blocks").insert(0, [new Y.XmlText("slow")]);
  const started = Date.now();
  const ok = await store.flushDurable([DOC], 300);
  const took = Date.now() - started;
  assert.equal(ok, false);
  assert.ok(took < 1500, `gave up after ${took} ms`);
  files.faults.delay = undefined;
  await store.close();
  files.detach();
});

function notesWorld() {
  const dir = mkdtempSync(join(tmpdir(), "notes-review8-w-"));
  const data = join(dir, "data");
  const zips = join(dir, "zips");
  mkdirSync(data, { recursive: true });
  mkdirSync(zips, { recursive: true });
  const storage = new Map();
  let picked = null;
  const boot = () => {
    const files = M.nodeFiles({ data, pzip00000001: zips });
    const hub = M.pageHub();
    const notes = new M.Notes({
      files,
      folders: M.fakeFolders(files, join(dir, "shared")),
      storage: { get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined), set: async (k, v) => void storage.set(k, structuredClone(v)) },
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
      stop: (opts) => notes.stop(opts).finally(() => files.detach()),
    };
  };
  return { boot };
}

const terminal = (j) => j && ["done", "failed", "cancelled"].includes(j.state);
const exportZip = (from, to) => {
  const files = {};
  for (let i = from; i < to; i++) files[`Export-aaaaaaaa-0000-4000-8000-000000000001/Page ${i} ${(i + 1).toString(16).padStart(32, "0")}.md`] = [new TextEncoder().encode(`# Page ${i}\n\nbody ${i}\n`), { level: 1 }];
  return M.fflate.zipSync(files);
};
const finished = async (n, job) =>
  until(async () => {
    const j = await n.status(job);
    return terminal(j) ? j : null;
  }, 20_000, "import ends");

test("9: a cancelled second import leaves nothing of it live, and the first stays as it was", async () => {
  const w = notesWorld();
  const n = w.boot();
  const ws = await n.start();
  assert.equal((await finished(n, await n.importZip(ws, exportZip(0, 3)))).state, "done");
  n.files.faults.readDelay = (root) => (root === "pzip00000001" ? 15 : 0);
  const job = await n.importZip(ws, exportZip(0, 60));
  await until(async () => {
    const j = await n.status(job);
    return terminal(j) || (j.state === "writing" && j.filesDone > 4);
  }, 20_000, "second import underway");
  await n.notes.call("importCancel", { job });
  const end = await finished(n, job);
  assert.equal(end.state, "cancelled");
  const tree = n.notes.treeOf(ws);
  const live = model.allPages(tree).filter((p) => !p.deleted && !model.isArchivedDeep(tree, p.id) && /^Page \d+$/.test(p.title));
  assert.deepEqual(live.map((p) => p.title).sort(), ["Page 0", "Page 1", "Page 2"], "only the first import's pages are live");
  await n.stop();
});

test("9: quitting during an import returns well inside a second and the next start trashes what it made", async () => {
  const w = notesWorld();
  const n = w.boot();
  const ws = await n.start();
  n.files.faults.readDelay = (root) => (root === "pzip00000001" ? 15 : 0);
  const job = await n.importZip(ws, exportZip(0, 200));
  await until(async () => {
    const j = await n.status(job);
    return terminal(j) || (j.state === "writing" && j.filesDone > 4);
  }, 20_000, "import underway");
  n.files.faults.readDelay = (root) => (root === "pzip00000001" ? 1500 : 0);
  await until(async () => (await n.status(job)).filesDone > 6 || terminal(await n.status(job)), 5000, "a slow read in flight");
  const before = await n.status(job);
  assert.ok(!terminal(before), `the import was still running at quit (${before.state}, ${before.filesDone})`);
  const started = Date.now();
  await n.stop();
  const took = Date.now() - started;
  assert.ok(took < 1000, `quit took ${took} ms`);
  await until(async () => terminal(await n.status(job)), 10_000, "the quit import settles");
  const again = w.boot();
  await again.start();
  await until(async () => (await again.status(job))?.state, 5000, "the interrupted import is known");
  const tree = again.notes.treeOf(ws);
  assert.deepEqual(model.allPages(tree).filter((p) => (p.title === "Notion import" || /^Page \d+$/.test(p.title)) && !model.isArchivedDeep(tree, p.id)).map((p) => p.title), []);
  await again.stop();
});

const D = M.database;
const withStatus = (rows = [u(301), u(302)]) => {
  const r = makeRecords({ rows });
  r.collections[u(100)].value.value.schema.stat = { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }, { id: "o2", value: "Done", color: "green" }] };
  for (const id of rows) r.blocks[id].value.value.properties.stat = [["Todo"]];
  return r;
};
const dbPage = (tree) => pageTitled(tree, "Tasks");

const entriesWithId = (doc, id) => {
  let n = D.viewMapOf(doc).has(id) ? 1 : 0;
  D.viewsOf(doc).forEach((e) => (n += e.get("id") === id ? 1 : 0));
  return n;
};

test("11: two Macs importing the same database for the first time end with one entry per view", async () => {
  const a = memorySink();
  const b = memorySink();
  await recordsImport(a, withStatus());
  await recordsImport(b, withStatus());
  const doc = a.docs.get(dbPage(a.tree).id);
  syncDocs(doc, b.docs.get(dbPage(b.tree).id));
  const views = D.readViews(doc);
  assert.ok(views.length >= 1);
  for (const v of views) assert.equal(entriesWithId(doc, v.id), 1, `view ${v.id} is stored once`);
});

function shareDevice() {
  const dir = mkdtempSync(join(tmpdir(), "notes-review8-s-"));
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

async function sharedPage() {
  const d = shareDevice();
  await d.notes.start();
  await until(() => d.notes.workspaces().every((w) => w.state === "ready"), 5000, "ready");
  const [home] = d.notes.workspaces();
  const { page } = await d.notes.call("createPage", { workspace: home.id, parent: "", kind: "page", title: "Trip plan" });
  const doc = await d.notes.spaceStore(home.id).get(`p-${page}`);
  doc.getXmlFragment("blocks").insert(0, [new Y.XmlText("flights on friday")]);
  await d.notes.whenIdle();
  const { workspace: share } = await d.notes.call("sharePage", { workspace: home.id, page });
  return { ...d, home, page, share };
}

const FAKE = "ab".repeat(32);

test("10: text that only looks like a file reference doesn't hold up Stop sharing", async () => {
  const { notes, home, page, share } = await sharedPage();
  const doc = await notes.spaceStore(share.id).get(`p-${page}`);
  doc.getXmlFragment("blocks").insert(1, [new Y.XmlText(` see file:${FAKE} for details`)]);
  await notes.whenIdle();
  const res = await notes.call("stopSharingPage", { workspace: share.id });
  assert.equal(res.stopped, true);
  assert.deepEqual(res.missing, []);
  assert.equal(res.workspace, home.id);
});

test("10: an attachment gone for good blocks Stop sharing until you choose to stop anyway, which keeps the rest", async () => {
  const { notes, home, page, share } = await sharedPage();
  model.updatePage(notes.treeOf(share.id), page, { cover: `file:${FAKE}` }, "x");
  await notes.whenIdle();
  const blocked = await notes.call("stopSharingPage", { workspace: share.id });
  assert.equal(blocked.stopped, false);
  assert.equal(blocked.missing.length, 1);
  assert.ok(notes.workspaces().some((w) => w.id === share.id), "still shared");
  const done = await notes.call("stopSharingPage", { workspace: share.id, anyway: true });
  assert.equal(done.stopped, true);
  assert.equal(done.missing.length, 1);
  assert.ok(!notes.workspaces().some((w) => w.id === share.id));
  assert.match(model.plainText(model.blocksOf(await notes.spaceStore(home.id).get(`p-${page}`))), /flights on friday/);
});

test("10: a damaged attachment is reported as missing, not as still downloading", async () => {
  const { files, notes, page, share } = await sharedPage();
  const real = await notes.access().putFile(share.id, new TextEncoder().encode("picture bytes"), "pic.png", "image/png");
  model.updatePage(notes.treeOf(share.id), page, { cover: real }, "x");
  await notes.whenIdle();
  const sha = real.slice(5);
  const dir = join(files.roots.get(share.folderId), "files");
  writeFileSync(join(dir, readdirSync(dir).find((f) => f.startsWith(sha))), "damaged");
  const res = await notes.call("stopSharingPage", { workspace: share.id });
  assert.equal(res.stopped, false);
  assert.equal(res.missing.length, 1);
});
