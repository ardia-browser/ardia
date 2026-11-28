import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load } from "./support/build.mjs";
import { WS, u, hex, makeRecords, memorySink, memoryVfs, zipImport, recordsImport, recordsReader, livePages, pageTitled, textOf, addParagraph, merge } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;

const HOME = `Home ${hex(u(1))}.md`;
const FILES = { [HOME]: "# Home\n\nfrom the zip\n" };

function editOnB(b, title, text) {
  const home = pageTitled(b.tree, "Home");
  b.tree.transact(() => b.tree.getMap("pages").get(home.id).set("title", title));
  addParagraph(b.docs.get(home.id), text);
  return home.id;
}

function untouched(a, b, ids) {
  for (const id of ids) {
    assert.equal(model.getPage(a.tree, id).title, model.getPage(b.tree, id).title, `page ${id} keeps its synced title`);
    assert.equal(textOf(a.docs.get(id)), textOf(b.docs.get(id)), `page ${id} keeps its synced body`);
  }
}

test("1: a ZIP import treats a page that synced in while it saved its journal as one already here, and never makes it again", async () => {
  const b = memorySink();
  b.sink.by = "mac-b";
  await zipImport(b, FILES);
  const home = editOnB(b, "Home, edited", "edited on B");
  const before = new Set(model.allPages(b.tree).map((p) => p.id));
  const a = memorySink();
  const plan = await M.planFor("notion", memoryVfs(FILES));
  const result = await M.writePlan(plan, a.sink, { title: "Notion import", icon: "📥" }, () => {}, () => false, 1_800_000_000_000, { sync: { workspace: WS, candidates: [] }, journal: async () => merge(a, b) });
  untouched(a, b, before);
  assert.equal(model.getPage(a.tree, home).title, "Home, edited");
  assert.match(textOf(a.docs.get(home)), /edited on B/);
  for (const id of before) assert.equal(model.getPage(a.tree, id).createdBy, "mac-b", `page ${id} isn't made again`);
  assert.equal(livePages(a.tree).filter((p) => p.parent === "").length, 1, "the landing page that synced in is the one used");
  assert.ok(before.has(result.root));
});

test("1: a records import treats a page that synced in while it saved its journal as one already here, and never makes it again", async () => {
  const b = memorySink();
  b.sink.by = "mac-b";
  await recordsImport(b, makeRecords());
  const home = editOnB(b, "Home, edited", "edited on B");
  const before = new Set(model.allPages(b.tree).map((p) => p.id));
  const a = memorySink();
  const result = await M.importNotionRecords(makeRecords(), a.sink, recordsReader(new Map()), { workspace: WS, now: 1_800_000_000_000, journal: async () => merge(a, b) });
  untouched(a, b, before);
  assert.equal(model.getPage(a.tree, home).title, "Home, edited");
  for (const id of before) assert.equal(model.getPage(a.tree, id).createdBy, "mac-b", `page ${id} isn't made again`);
  assert.ok(result.pageIds.length > 0);
});

function journalWorld(failing) {
  const storage = new Map();
  const sink = memorySink();
  const reads = new Map();
  const imports = new M.Imports({
    host: {
      files: M.nodeFiles({ data: mkdtempSync(join(tmpdir(), "notes-review13-")) }),
      folders: null,
      storage: {
        get: async (k) => {
          reads.set(k, (reads.get(k) ?? 0) + 1);
          if ((failing.get(k) ?? 0) > 0) {
            failing.set(k, failing.get(k) - 1);
            throw new Error(`reading ${k} failed`);
          }
          return storage.has(k) ? structuredClone(storage.get(k)) : undefined;
        },
        set: async (k, v) => void storage.set(k, structuredClone(v)),
      },
      appleNotes: null,
    },
    now: () => Date.now(),
    log: () => {},
    target: async () => sink.sink,
    opened: () => {},
  });
  const root = model.createPage(sink.tree, { id: "aaaaaaaaaaaa", parent: "", kind: "page", title: "Half an import", by: "tester", now: 5 });
  const id = "abcdefabcdef";
  storage.set("importRunning.index", [id]);
  storage.set(`importRunning.${id}`, { id, source: "notion", workspace: "ws1", root: null, title: "", startedAt: 1, rootChunks: 1 });
  storage.set(`importRunning.${id}.roots.0`, [root]);
  return { storage, sink, imports, id, root, live: () => !model.getPage(sink.tree, root).archivedAt };
}

for (const [what, key] of [
  ["its header", (id) => `importRunning.${id}`],
  ["its first root chunk", (id) => `importRunning.${id}.roots.0`],
  ["the index", () => "importRunning.index"],
]) {
  test(`2: a read of ${what} that fails once keeps the journal, and the next recovery moves the page to the trash`, async () => {
    const failing = new Map();
    const w = journalWorld(failing);
    failing.set(key(w.id), 1);
    await w.imports.recover();
    assert.ok(w.storage.get(`importRunning.${w.id}`), "the journal stays");
    assert.deepEqual(w.storage.get("importRunning.index"), [w.id]);
    assert.ok(w.live(), "nothing is decided from a read that failed");
    await w.imports.recover();
    assert.ok(!w.live(), "the retry finds the interrupted page and trashes it");
    assert.equal(w.storage.get(`importRunning.${w.id}`), null, "and only then clears the journal");
  });
}

test("3: two Macs splitting the same unowned group end with one page holding it once", async () => {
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
  const sync = (x, y) => {
    Y.applyUpdate(x, Y.encodeStateAsUpdate(y));
    Y.applyUpdate(y, Y.encodeStateAsUpdate(x));
  };
  sync(docA, docB);
  const page = "pppppppppppp";
  const destA = new Y.Doc();
  const destB = new Y.Doc();
  for (const [doc, dest, by] of [[docA, destA, "mac-a"], [docB, destB, "mac-b"]]) for (const { copy } of M.takeExtraCopies(doc, by)) M.fillSeparatedPage(dest, page, copy);
  sync(destA, destB);
  const groups = (doc) => doc.getXmlFragment("blocks").toArray().filter((n) => n instanceof Y.XmlElement && n.nodeName === "blockGroup").length;
  assert.equal(groups(destA), 2, "the merge brings both clones together");
  assert.deepEqual([...M.takeExtraCopies(destA, "mac-a"), ...M.takeExtraCopies(destB, "mac-b")], [], "a same-content clone isn't split again");
  sync(destA, destB);
  assert.equal(groups(destA), 1);
  assert.equal(groups(destB), 1);
  assert.equal(textOf(destA), textOf(destB));
  assert.equal((textOf(destA).match(/second|first/g) ?? []).length, 1, "the moved text shows once");
});
