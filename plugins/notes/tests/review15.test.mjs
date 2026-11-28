import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load } from "./support/build.mjs";
import { addParagraph, block, hex, makeRecords, memorySink, pageTitled, recordsImport, recordsReader, textOf, u, zipImport } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;
const D = M.database;
const review = (s) => M.listReview(s.tree);
const host = (s, extra = {}) => ({ tree: s.tree, by: "tester", now: 1_900_000_000_000, doc: async (page) => s.docs.get(page) ?? s.sink.newDoc(page), newDoc: (page) => s.sink.newDoc(page), ...extra });
const parentOf = (s, id) => model.getPage(s.tree, id).parent;
const move = (s, id, parent) => s.tree.transact(() => s.tree.getMap("pages").get(id).set("parent", parent));

function cycleFree(s) {
  for (const page of model.allPages(s.tree)) {
    const seen = new Set();
    let at = page.id;
    while (at) {
      assert.ok(!seen.has(at), `${page.title} sits under itself`);
      seen.add(at);
      at = model.getPage(s.tree, at)?.parent ?? "";
    }
  }
}

async function conflicted() {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  addParagraph(s.docs.get(home.id), "mine");
  await recordsImport(s, makeRecords({ body: "notion two" }));
  return { s, home };
}

test("5: a choice paused during the history write is dropped when a newer import replaces its entry", async () => {
  const { s, home } = await conflicted();
  const first = review(s)[0];
  let release;
  const gate = new Promise((r) => (release = r));
  let saving;
  const saved = new Promise((r) => (saving = r));
  const pending = M.resolveReview(host(s, { keepVersion: async () => (saving(), gate) }), first.id, "notion", first.version);
  await saved;
  await recordsImport(s, makeRecords({ body: "notion three" }));
  const second = review(s)[0];
  assert.notEqual(second.version, first.version);
  release();
  assert.equal(await pending, null, "the older choice isn't applied");
  const text = textOf(s.docs.get(home.id));
  assert.match(text, /mine/);
  assert.doesNotMatch(text, /notion two/);
  assert.deepEqual(review(s).map((i) => i.version), [second.version], "the newer entry stays");
  assert.equal(model.allPages(s.tree).filter((p) => p.title.endsWith("(before Notion's version)")).length, 0, "nothing went to the Trash for it");
});

test("5: a newer import that applies Notion's change drops the older entry, so its choice can't apply", async () => {
  const { s, home } = await conflicted();
  const first = review(s)[0];
  const doc = s.docs.get(home.id);
  const group = doc.getXmlFragment("blocks").get(0);
  doc.transact(() => group.delete(group.length - 1, 1));
  await recordsImport(s, makeRecords({ body: "notion three" }));
  assert.match(textOf(doc), /notion three/, "the newer import applied");
  assert.deepEqual(review(s), [], "and the older entry is gone");
  assert.equal(await M.resolveReview(host(s), first.id, "notion", first.version), null);
  assert.match(textOf(doc), /notion three/);
});

test("6: an attachment two pages share that fails to read leaves both pages' files as they were", async () => {
  const key = "attachment:aaaaaaaa-0000-4000-8000-000000000001:pic.png";
  const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 7]);
  const recs = () => {
    const other = block(u(37), "page", { parent_table: "block", parent_id: u(1), properties: { title: [["Other"]] }, content: [u(38)] });
    const r = makeRecords({ homeContent: [u(2), u(3), u(60), u(37)], extraBlocks: [block(u(3), "image", { properties: { source: [[key]] } }), other, block(u(38), "image", { parent_id: u(37), properties: { source: [[key]] } })] });
    r.files[key] = { path: "files/pic.png", name: "pic.png", size: PNG.length };
    return r;
  };
  const s = memorySink();
  await recordsImport(s, recs(), recordsReader(new Map([["files/pic.png", PNG]])));
  const pages = ["Home", "Other"].map((t) => pageTitled(s.tree, t).id);
  const before = pages.map((id) => JSON.stringify(s.docs.get(id).getXmlFragment("blocks").toJSON()));
  for (const b of before) assert.match(b, /file:[0-9a-f]{64}/);
  const res = await recordsImport(s, recs(), { read: async () => Promise.reject(new Error("gone")), size: () => PNG.length });
  assert.deepEqual(pages.map((id) => JSON.stringify(s.docs.get(id).getXmlFragment("blocks").toJSON())), before, "neither page loses its image");
  assert.equal(res.complete, false);
});

const recordsTree = (nested) => {
  const a = block(u(36), "page", { parent_table: "block", parent_id: u(1), properties: { title: [["A"]] }, content: nested ? [u(37)] : [] });
  const b = block(u(37), "page", { parent_table: "block", parent_id: nested ? u(36) : u(1), properties: { title: [["B"]] }, content: [] });
  return makeRecords({ homeContent: nested ? [u(2), u(60), u(36)] : [u(2), u(60), u(36), u(37)], extraBlocks: [a, b] });
};

test("7: a Notion move that would put a page under itself is held for review in a records import", async () => {
  const s = memorySink();
  await recordsImport(s, recordsTree(false));
  const a = pageTitled(s.tree, "A").id;
  const b = pageTitled(s.tree, "B").id;
  const home = pageTitled(s.tree, "Home").id;
  move(s, a, b);
  const res = await recordsImport(s, recordsTree(true));
  cycleFree(s);
  assert.equal(parentOf(s, a), b, "the move made here stays");
  assert.equal(parentOf(s, b), home, "Notion's move isn't applied");
  assert.ok(res.conflicts >= 1);
  assert.ok(review(s).some((i) => i.page === b), "it waits for review");
  for (const item of review(s)) await M.resolveReview(host(s), item.id, "notion", item.version);
  cycleFree(s);
});

const zipTree = (nested) => {
  const home = `Home ${hex(u(1))}`;
  const a = `A ${hex(u(36))}`;
  const b = `B ${hex(u(37))}`;
  return nested ? { [`${home}.md`]: "# Home\n", [`${home}/${a}.md`]: "# A\n", [`${home}/${a}/${b}.md`]: "# B\n" } : { [`${home}.md`]: "# Home\n", [`${home}/${a}.md`]: "# A\n", [`${home}/${b}.md`]: "# B\n" };
};

test("7: a Notion move that would put a page under itself is held for review in a ZIP import", async () => {
  const s = memorySink();
  await zipImport(s, zipTree(false));
  const a = pageTitled(s.tree, "A").id;
  const b = pageTitled(s.tree, "B").id;
  const home = pageTitled(s.tree, "Home").id;
  move(s, a, b);
  const res = await zipImport(s, zipTree(true));
  cycleFree(s);
  assert.equal(parentOf(s, a), b);
  assert.equal(parentOf(s, b), home);
  assert.ok(res.conflicts >= 1);
  for (const item of review(s)) await M.resolveReview(host(s), item.id, "notion", item.version);
  cycleFree(s);
});

test("8: a partial ZIP leaves a page whose parent isn't in it where it is", async () => {
  const s = memorySink();
  const a = `A ${hex(u(11))}`;
  const c = `C ${hex(u(13))}`;
  await zipImport(s, { [`${a}.md`]: "# A\n", [`${a}/${c}.md`]: "# C\n" });
  const pa = pageTitled(s.tree, "A").id;
  const pc = pageTitled(s.tree, "C").id;
  await zipImport(s, { [`${c}.md`]: "# C\n\nchanged\n" });
  assert.equal(parentOf(s, pc), pa, "C stays under A");
  assert.match(textOf(s.docs.get(pc)), /changed/);
});

test("8: a page moved here into an export's scope isn't listed as removed in Notion", async () => {
  const s = memorySink();
  const a = `A ${hex(u(11))}`;
  const b = `B ${hex(u(12))}`;
  await zipImport(s, { [`${a}.md`]: "# A\n", [`${b}.md`]: "# B\n", [`${b}/C ${hex(u(13))}.md`]: "# C\n" });
  move(s, pageTitled(s.tree, "C").id, pageTitled(s.tree, "A").id);
  await zipImport(s, { [`${a}.md`]: "# A\n" });
  assert.deepEqual(review(s).filter((i) => i.kind === "removed").map((i) => i.title), [], "C was under B in Notion, outside this export");
});

test("9: a ZIP column whose cells are all blank keeps its type and options", async () => {
  const table = `Tasks ${hex(u(60))}.csv`;
  const s = memorySink();
  await zipImport(s, { [table]: "Name,Stage\nApples,Todo\nPears,Todo\nPlums,Done\n" });
  const doc = s.docs.get(pageTitled(s.tree, "Tasks").id);
  const stage = D.readSchema(doc).find((p) => p.name === "Stage");
  assert.equal(stage.type, "select");
  await zipImport(s, { [table]: "Name,Stage\nApples,\nPears,\nPlums,\n" });
  const after = D.readSchema(doc).find((p) => p.id === stage.id);
  assert.equal(after.type, "select", "blank cells are no evidence of a new type");
  assert.deepEqual(after.options.map((o) => o.name).sort(), ["Done", "Todo"]);
});

test("10: an explicit showPreview false changes the body print, a missing one equals the default", () => {
  const print = (attrs) => {
    const doc = new Y.Doc();
    const group = new Y.XmlElement("blockGroup");
    const box = new Y.XmlElement("blockContainer");
    const image = new Y.XmlElement("image");
    for (const [k, v] of Object.entries(attrs)) image.setAttribute(k, v);
    box.insert(0, [image]);
    group.insert(0, [box]);
    doc.getXmlFragment("blocks").insert(0, [group]);
    return M.bodyPrint(doc.getXmlFragment("blocks"));
  };
  assert.equal(print({ url: "file:x" }), print({ url: "file:x", showPreview: true }));
  assert.notEqual(print({ url: "file:x" }), print({ url: "file:x", showPreview: false }));
  assert.notEqual(print({ url: "file:x" }), print({ url: "file:x", previewWidth: 300 }));
});

test("11: Use Notion's stops when the real History can't write the version", async () => {
  const { s, home } = await conflicted();
  const item = review(s)[0];
  const files = M.nodeFiles({ data: mkdtempSync(join(tmpdir(), "notes-review15-")) });
  files.faults.write = () => true;
  files.faults.append = () => -1;
  const history = new M.History(M.ardiaFileStore(files, "data", "history"), "dev", { now: () => 1_900_000_000_000, setTimeout, clearTimeout });
  await assert.rejects(M.resolveReview(host(s, { keepVersion: (page, doc) => history.snapshot("ws", page, doc) }), item.id, "notion", item.version));
  assert.match(textOf(s.docs.get(home.id)), /mine/, "nothing was replaced");
  assert.doesNotMatch(textOf(s.docs.get(home.id)), /notion two/);
  assert.equal(review(s).length, 1);
  files.detach();
});
