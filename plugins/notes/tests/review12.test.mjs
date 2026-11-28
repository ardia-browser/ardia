import { test } from "node:test";
import assert from "node:assert/strict";
import { load } from "./support/build.mjs";
import { addParagraph, block, hex, makeRecords, memorySink, pageTitled, recordsImport, recordsReader, textOf, u, zipImport } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;
const D = M.database;
const review = (s) => M.listReview(s.tree);
const host = (s) => ({ tree: s.tree, by: "tester", now: 1_900_000_000_000, doc: async (page) => s.docs.get(page) ?? s.sink.newDoc(page), newDoc: (page) => s.sink.newDoc(page) });
const resolve = async (s, choice, filter = () => true) => {
  const out = [];
  for (const item of review(s).filter(filter)) out.push(await M.resolveReview(host(s), item.id, choice, item.version));
  return out;
};
const withNotes = (value, title) => {
  const r = makeRecords({ rows: [u(301)] });
  r.collections[u(100)].value.value.schema.txt = { name: "Notes", type: "text" };
  r.blocks[u(301)].value.value.properties.txt = [[value]];
  if (title) r.blocks[u(301)].value.value.properties.title = [[title]];
  return r;
};
const notesProp = (s) => D.readSchema(s.docs.get(pageTitled(s.tree, "Tasks").id)).find((p) => p.name === "Notes").id;

test("B1: Use Notion's on a row puts the row as it was, values and all, in the Trash", async () => {
  const s = memorySink();
  await recordsImport(s, withNotes("from notion"));
  const row = pageTitled(s.tree, "Row 301");
  const pid = notesProp(s);
  s.tree.transact(() => s.tree.getMap("pages").get(row.id).get("props").set(pid, "mine"));
  await recordsImport(s, withNotes("notion changed it"));
  assert.equal(review(s).length, 1);
  await resolve(s, "notion");
  const kept = model.allPages(s.tree).find((p) => p.title.endsWith("(before Notion's version)"));
  assert.ok(kept && kept.archivedAt > 0);
  assert.equal(kept.props[pid], "mine", "the old values go to the Trash with it");
  assert.equal(model.getPage(s.tree, row.id).props[pid], "notion changed it");
});

test("B2: a re-import whose attachment fails to read keeps the existing file", async () => {
  const key = "attachment:aaaaaaaa-0000-4000-8000-000000000001:pic.png";
  const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 1]);
  const recs = (body) => {
    const r = makeRecords({ body, homeContent: [u(2), u(3), u(60)], extraBlocks: [block(u(3), "image", { properties: { source: [[key]] } })] });
    r.files[key] = { path: "files/pic.png", name: "pic.png", size: PNG.length };
    return r;
  };
  const s = memorySink();
  await recordsImport(s, recs("one"), recordsReader(new Map([["files/pic.png", PNG]])));
  const home = pageTitled(s.tree, "Home");
  const before = JSON.stringify(s.docs.get(home.id).getXmlFragment("blocks").toJSON());
  assert.match(before, /file:[0-9a-f]{64}/);
  const res = await recordsImport(s, recs("two"), { read: async () => Promise.reject(new Error("gone")), size: () => PNG.length });
  assert.equal(JSON.stringify(s.docs.get(home.id).getXmlFragment("blocks").toJSON()), before, "the page keeps its working image");
  assert.equal(res.complete, false);
});

const TABLE = `Tasks ${hex(u(60))}.csv`;
const csv = (header, lines) => ({ [TABLE]: `${header}\n${lines.join("\n")}\n` });
const zipDb = (s) => s.docs.get(pageTitled(s.tree, "Tasks").id);

test("B3: zip re-import never matches anonymous rows by title, never hides a column, and keeps an option renamed here", async () => {
  const s = memorySink();
  await zipImport(s, csv("Name,Tags,Status", ["Apples,a,Todo"]));
  const apples = pageTitled(s.tree, "Apples");
  const doc = zipDb(s);
  const status = D.readSchema(doc).find((p) => p.name === "Status");
  const todo = status.options.find((o) => o.name === "Todo");
  D.updateOption(doc, status.id, todo.id, { name: "To do" });
  await zipImport(s, csv("Name,Status", ["Apples,Todo", "Pears,Todo"]));
  const schema = D.readSchema(doc);
  assert.ok(schema.some((p) => p.name === "Tags"), "a column the export dropped stays");
  const after = schema.find((p) => p.id === status.id);
  assert.ok(after.options.some((o) => o.id === todo.id && o.name === "To do"), "the local rename stays");
  const original = JSON.stringify(model.getPage(s.tree, apples.id).props);
  await zipImport(s, csv("Name,Status", ["Apples,Done"]));
  const rows = model.allPages(s.tree).filter((p) => p.title === "Apples" && !p.archivedAt);
  assert.ok(rows.length >= 2, "a changed anonymous row arrives as its own row instead of taking another by title");
  assert.equal(JSON.stringify(model.getPage(s.tree, apples.id).props), original, "the first Apples row isn't overwritten by a row that only shares its title");
});

async function conflicted() {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  addParagraph(s.docs.get(home.id), "mine");
  await recordsImport(s, makeRecords({ body: "notion two" }));
  return { s, home };
}

test("B4: a newer import drops a stale conflict, replaces an older one, and an old choice can't apply", async () => {
  const { s, home } = await conflicted();
  const first = review(s)[0];
  await recordsImport(s, makeRecords());
  assert.deepEqual(review(s), [], "Notion going back drops the conflict");
  await recordsImport(s, makeRecords({ body: "notion three" }));
  const second = review(s)[0];
  assert.notEqual(second.version, first.version);
  assert.equal(await M.resolveReview(host(s), second.id, "notion", first.version), null, "a choice made on the older version isn't applied");
  assert.equal(review(s).length, 1, "and the newer conflict stays");
  assert.match(textOf(s.docs.get(home.id)), /mine/);
  await M.resolveReview(host(s), second.id, "notion", second.version);
  assert.match(textOf(s.docs.get(home.id)), /notion three/);
});

test("B4: a column conflict follows the newest import", async () => {
  const withStatus = (options) => {
    const r = makeRecords({ rows: [u(301)] });
    r.collections[u(100)].value.value.schema.stat = { name: "Status", type: "select", options };
    return r;
  };
  const s = memorySink();
  await recordsImport(s, withStatus([{ id: "o1", value: "Todo", color: "gray" }]));
  const doc = s.docs.get(pageTitled(s.tree, "Tasks").id);
  const stat = D.readSchema(doc).find((p) => p.name === "Status");
  D.addOption(doc, stat.id, "Mine", { color: "red" });
  await recordsImport(s, withStatus([{ id: "o1", value: "Todo", color: "gray" }, { id: "o2", value: "Two", color: "blue" }]));
  const one = review(s).find((i) => i.kind === "column");
  await recordsImport(s, withStatus([{ id: "o1", value: "Todo", color: "gray" }, { id: "o3", value: "Three", color: "green" }]));
  const two = review(s).find((i) => i.kind === "column");
  assert.notEqual(two.version, one.version, "the newer import's version replaces the first");
  await M.resolveReview(host(s), two.id, "notion", two.version);
  assert.ok(D.readSchema(doc).find((p) => p.id === stat.id).options.some((o) => o.name === "Three"));
});

test("B5: a move made here stays, and a move made only in Notion arrives", async () => {
  const child = (parent) => block(u(36), "page", { parent_table: "block", parent_id: parent, properties: { title: [["Child"]] } });
  const other = block(u(37), "page", { parent_table: "block", parent_id: u(1), properties: { title: [["Other"]] }, content: [] });
  const recs = (parent) => {
    const r = makeRecords({ homeContent: parent === u(1) ? [u(2), u(60), u(36), u(37)] : [u(2), u(60), u(37)], extraBlocks: [child(parent), { ...other, content: parent === u(37) ? [u(36)] : [] }] });
    return r;
  };
  const s = memorySink();
  await recordsImport(s, recs(u(1)));
  const kid = pageTitled(s.tree, "Child");
  const home = pageTitled(s.tree, "Home");
  const elsewhere = pageTitled(s.tree, "Other");
  await recordsImport(s, recs(u(37)));
  assert.equal(model.getPage(s.tree, kid.id).parent, elsewhere.id, "a move made only in Notion arrives");
  s.tree.transact(() => s.tree.getMap("pages").get(kid.id).set("parent", home.id));
  const res = await recordsImport(s, recs(u(37)));
  assert.equal(model.getPage(s.tree, kid.id).parent, home.id, "a move made here stays");
  assert.equal(res.conflicts, 0);
});

test("fingerprints: editor defaults and a newly tracked field don't make conflicts", async () => {
  const s = memorySink();
  await recordsImport(s, makeRecords());
  const home = pageTitled(s.tree, "Home");
  const doc = s.docs.get(home.id);
  doc.getXmlFragment("blocks").get(0).get(0).get(0).setAttribute("textColor", "default");
  const imported = s.tree.getMap("pages").get(home.id).get("imported");
  const prints = JSON.parse(imported.get("fpmap"));
  delete prints["f:coverY"];
  delete prints["f:smallText"];
  s.tree.transact(() => imported.set("fpmap", JSON.stringify(prints)));
  s.tree.transact(() => s.tree.getMap("pages").get(home.id).set("title", "Home, mine"));
  const res = await recordsImport(s, makeRecords());
  assert.equal(res.conflicts, 0);
  assert.equal(model.getPage(s.tree, home.id).title, "Home, mine");
});

test("a page-only zip lists as removed only pages under the pages it covers", async () => {
  const s = memorySink();
  const a = `A ${hex(u(11))}`;
  await zipImport(s, { [`${a}.md`]: "# A\n", [`${a}/C ${hex(u(13))}.md`]: "# C\n", [`B ${hex(u(12))}.md`]: "# B\n" });
  await zipImport(s, { [`${a}.md`]: "# A\n" });
  const removed = review(s).filter((i) => i.kind === "removed").map((i) => i.title);
  assert.deepEqual(removed, ["C"], "B wasn't in this export's scope, C was");
});

test("Keep both on a row adds a new row holding Notion's values", async () => {
  const s = memorySink();
  await recordsImport(s, withNotes("from notion"));
  const row = pageTitled(s.tree, "Row 301");
  const pid = notesProp(s);
  s.tree.transact(() => s.tree.getMap("pages").get(row.id).get("props").set(pid, "mine"));
  await recordsImport(s, withNotes("notion changed it"));
  await resolve(s, "both");
  const db = pageTitled(s.tree, "Tasks");
  const rows = D.databaseRows(s.tree, db.id);
  assert.equal(rows.length, 2, "a new row in the same database");
  const copy = rows.find((r) => r.id !== row.id);
  assert.equal(copy.props[pid], "notion changed it");
  assert.equal(model.getPage(s.tree, row.id).props[pid], "mine");
});

test("Use Notion's stops when the page can't be saved to history first", async () => {
  const { s, home } = await conflicted();
  const item = review(s)[0];
  await assert.rejects(M.resolveReview({ ...host(s), keepVersion: async () => Promise.reject(new Error("history is full")) }, item.id, "notion", item.version), /history is full/);
  assert.match(textOf(s.docs.get(home.id)), /mine/, "nothing was replaced");
  assert.equal(review(s).length, 1);
});
