import { test } from "node:test";
import assert from "node:assert/strict";
import { load } from "./support/build.mjs";
import { block, hex, makeRecords, memorySink, memoryVfs, pageTitled, PNG, recordsImport, recordsReader, u, WS, zipImport } from "./support/importWorld.mjs";

const M = await load();
const { model } = M;
const D = M.database;
const review = (s) => M.listReview(s.tree);
const host = (s, extra = {}) => ({ tree: s.tree, by: "tester", now: 1_900_000_000_000, doc: async (page) => s.docs.get(page) ?? s.sink.newDoc(page), newDoc: (page) => s.sink.newDoc(page), ...extra });
const visible = (s, id) => !model.isArchivedDeep(s.tree, id);
const trashJournaled = (s, ids, now = 1_850_000_000_000) => {
  for (const id of ids) {
    const entry = s.tree.getMap("pages").get(id);
    if (entry) M.trashByImport(s.tree, entry, "tester", now);
  }
};

async function cancelledRecords(s, records) {
  const journaled = [];
  let stop = false;
  await assert.rejects(
    M.importNotionRecords(records, s.sink, recordsReader(new Map()), {
      workspace: WS,
      now: 1_800_000_000_000,
      journal: async (ids) => void journaled.push(...ids),
      progress: () => (stop = true),
      cancelled: () => stop,
    }),
  );
  trashJournaled(s, journaled);
  return journaled;
}

async function cancelledZip(s, files) {
  const plan = await M.planFor("notion", memoryVfs(files));
  const journaled = [];
  let stop = false;
  await assert.rejects(
    M.writePlan(plan, s.sink, { title: "Notion import", icon: "📥" }, () => (stop = true), () => stop, 1_800_000_000_000, {
      sync: { workspace: WS, candidates: M.readImports(s.tree) },
      journal: async (ids) => void journaled.push(...ids),
    }),
  );
  trashJournaled(s, journaled);
  return journaled;
}

test("records: an undone import comes back live when imported again", async () => {
  const s = memorySink();
  const first = await recordsImport(s, makeRecords());
  const home = first.roots[0];
  assert.deepEqual(M.undoImport(s.tree, M.notionRecordId(makeRecords().spaceId), "tester", 1_850_000_000_000), [home]);
  assert.equal(visible(s, home), false);
  await recordsImport(s, makeRecords());
  assert.equal(model.getPage(s.tree, home).archivedAt, 0, "Home is back in the sidebar");
  assert.equal(visible(s, pageTitled(s.tree, "Tasks").id), true);
});

test("records: a cancelled import's pages come back live when imported again", async () => {
  const s = memorySink();
  const journaled = await cancelledRecords(s, makeRecords());
  assert.ok(journaled.length);
  for (const id of journaled) assert.ok(model.getPage(s.tree, id).archivedAt > 0, "the cancel put it in the Trash");
  await recordsImport(s, makeRecords());
  for (const id of journaled) assert.equal(model.getPage(s.tree, id).archivedAt, 0);
  assert.equal(visible(s, pageTitled(s.tree, "Home").id), true);
});

test("records: a page you put in the Trash yourself stays there when imported again", async () => {
  const s = memorySink();
  const first = await recordsImport(s, makeRecords());
  const home = first.roots[0];
  model.archivePage(s.tree, home, "tester", 1_850_000_000_000);
  await recordsImport(s, makeRecords());
  assert.equal(model.getPage(s.tree, home).archivedAt, 1_850_000_000_000);
});

test("records: a page the import trashed, then restored and trashed by you, stays in the Trash", async () => {
  const s = memorySink();
  const first = await recordsImport(s, makeRecords());
  const home = first.roots[0];
  M.undoImport(s.tree, M.notionRecordId(makeRecords().spaceId), "tester", 1_850_000_000_000);
  model.restorePage(s.tree, home, "tester");
  model.archivePage(s.tree, home, "tester", 1_860_000_000_000);
  await recordsImport(s, makeRecords());
  assert.equal(model.getPage(s.tree, home).archivedAt, 1_860_000_000_000);
});

const zipFiles = (extra = {}) => {
  const home = `Home ${hex(u(1))}`;
  return { [`${home}.md`]: "# Home\n", [`${home}/A ${hex(u(36))}.md`]: "# A\n", ...extra };
};

test("ZIP: an undone import comes back live when imported again", async () => {
  const s = memorySink();
  const first = await zipImport(s, zipFiles());
  assert.deepEqual(M.undoImport(s.tree, first.recordId, "tester", 1_850_000_000_000), [first.root]);
  await zipImport(s, zipFiles());
  assert.equal(model.getPage(s.tree, first.root).archivedAt, 0);
  assert.equal(visible(s, pageTitled(s.tree, "A").id), true);
});

test("ZIP: pages a cancelled import added under an earlier one come back live when imported again", async () => {
  const s = memorySink();
  await zipImport(s, zipFiles());
  const more = zipFiles({ [`Home ${hex(u(1))}/B ${hex(u(37))}.md`]: "# B\n" });
  const journaled = await cancelledZip(s, more);
  assert.ok(journaled.length, "the cancelled import journaled the page it added");
  for (const id of journaled) assert.ok(model.getPage(s.tree, id).archivedAt > 0);
  await zipImport(s, more);
  for (const id of journaled) assert.equal(model.getPage(s.tree, id).archivedAt, 0, "B is back in the sidebar");
  assert.equal(visible(s, pageTitled(s.tree, "B").id), true);
});

test("ZIP: a page you put in the Trash yourself stays there when imported again", async () => {
  const s = memorySink();
  await zipImport(s, zipFiles());
  const a = pageTitled(s.tree, "A").id;
  model.archivePage(s.tree, a, "tester", 1_850_000_000_000);
  await zipImport(s, zipFiles());
  assert.equal(model.getPage(s.tree, a).archivedAt, 1_850_000_000_000);
});

const STATUS = { stat: { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }] } };
const withColumns = (schema) => {
  const r = makeRecords({ rows: [u(301)] });
  Object.assign(r.collections[u(100)].value.value.schema, schema);
  return r;
};

test("Use Notion's on a column keeps the database's earlier version first", async () => {
  const s = memorySink();
  await recordsImport(s, withColumns(STATUS));
  const tasks = pageTitled(s.tree, "Tasks").id;
  const doc = s.docs.get(tasks);
  const status = D.readSchema(doc).find((p) => p.name === "Status");
  D.addOption(doc, status.id, "Mine", { color: "red" });
  await recordsImport(s, withColumns({ stat: { name: "Status", type: "select", options: [{ id: "o1", value: "Todo", color: "gray" }, { id: "o9", value: "Notion only", color: "blue" }] } }));
  const item = review(s).find((i) => i.kind === "column");
  assert.ok(item);
  const kept = [];
  assert.equal(await M.resolveReview(host(s, { keepVersion: async (page, d) => void kept.push([page, D.readSchema(d).find((p) => p.id === status.id).options.map((o) => o.name)]) }), item.id, "notion", item.version), "notion");
  assert.deepEqual(kept, [[tasks, ["Todo", "Mine"]]], "History got the version before Notion's");
  const copies = model.allPages(s.tree).filter((p) => p.title === "Tasks (before Notion's version)");
  assert.equal(copies.length, 1, "a copy went to the Trash");
  assert.ok(copies[0].archivedAt > 0);
  assert.ok(D.readSchema(s.docs.get(copies[0].id)).find((p) => p.id === status.id).options.some((o) => o.name === "Mine"), "the copy has the column as it was");
  assert.ok(!D.readSchema(doc).find((p) => p.id === status.id).options.some((o) => o.name === "Mine"), "the database took Notion's column");
});

test("Use Notion's on a column stops when the version can't be kept", async () => {
  const s = memorySink();
  await recordsImport(s, withColumns(STATUS));
  const doc = s.docs.get(pageTitled(s.tree, "Tasks").id);
  const status = D.readSchema(doc).find((p) => p.name === "Status");
  D.addOption(doc, status.id, "Mine", { color: "red" });
  await recordsImport(s, withColumns({ stat: { name: "Status", type: "select", options: [{ id: "o9", value: "Notion only", color: "blue" }] } }));
  const item = review(s).find((i) => i.kind === "column");
  await assert.rejects(M.resolveReview(host(s, { keepVersion: async () => Promise.reject(new Error("history is full")) }), item.id, "notion", item.version), /history is full/);
  assert.ok(D.readSchema(doc).find((p) => p.id === status.id).options.some((o) => o.name === "Mine"));
  assert.equal(review(s).length, 1);
});

const KEY = "attachment:aaaaaaaa-0000-4000-8000-000000000001:pic.png";
const withImage = () => {
  const r = makeRecords({ homeContent: [u(2), u(3), u(60)], extraBlocks: [block(u(3), "image", { properties: { source: [[KEY]] } })] });
  r.files[KEY] = { path: "files/pic.png", name: "pic.png", size: PNG.length };
  return r;
};

test("records: a page first made by a partial import isn't a conflict when the full import follows", async () => {
  const s = memorySink();
  const partial = await recordsImport(s, withImage(), { read: async () => Promise.reject(new Error("gone")), size: () => PNG.length });
  assert.equal(partial.complete, false);
  const home = pageTitled(s.tree, "Home").id;
  const full = await recordsImport(s, withImage(), recordsReader(new Map([["files/pic.png", PNG]])));
  assert.equal(full.conflicts, 0);
  assert.deepEqual(review(s), []);
  assert.match(JSON.stringify(s.docs.get(home).getXmlFragment("blocks").toJSON()), /file:[0-9a-f]{64}/, "the full import filled in the image");
});

test("ZIP: a page first made by a partial import isn't a conflict when the full import follows", async () => {
  const s = memorySink();
  const home = `Home ${hex(u(1))}`;
  const page = { [`${home}.md`]: "# Home\n", [`${home}/A ${hex(u(36))}.md`]: "# A\n\n![pic](A%20" + hex(u(36)) + "/pic.png)\n" };
  const partial = await zipImport(s, page);
  assert.equal(partial.complete, false);
  const a = pageTitled(s.tree, "A").id;
  const full = await zipImport(s, { ...page, [`${home}/A ${hex(u(36))}/pic.png`]: PNG });
  assert.equal(full.conflicts, 0);
  assert.deepEqual(review(s), []);
  assert.match(JSON.stringify(s.docs.get(a).getXmlFragment("blocks").toJSON()), /file:[0-9a-f]{64}/);
});
