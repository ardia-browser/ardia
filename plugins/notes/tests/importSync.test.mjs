import { test, after } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { load, until } from "./support/build.mjs";

const M = await load();
const { model, database: D, fflate } = M;
const FIX = fileURLToPath(new URL("./fixtures/import/notion/", import.meta.url));
const cleanups = [];
after(async () => {
  for (const fn of cleanups.reverse()) await fn();
});

function exportFiles(prefix) {
  const out = {};
  const walk = (dir) => {
    for (const name of readdirSync(dir)) {
      const full = join(dir, name);
      if (statSync(full).isDirectory()) walk(full);
      else out[`${prefix}/${relative(FIX, full)}`] = new Uint8Array(readFileSync(full));
    }
  };
  walk(FIX);
  return out;
}

const zipOf = (files) => fflate.zipSync(Object.fromEntries(Object.entries(files).map(([path, data]) => [path, [data, { level: 6 }]])));

async function notesWith() {
  const data = mkdtempSync(join(tmpdir(), "notes-sync-data-"));
  const zips = mkdtempSync(join(tmpdir(), "notes-sync-zips-"));
  const files = M.nodeFiles({ data, pzipsync00001: zips });
  cleanups.push(() => files.detach());
  const reads = [];
  const read = files.read.bind(files);
  files.read = (path, options) => {
    reads.push(path);
    return read(path, options);
  };
  const storage = new Map();
  const hub = M.pageHub();
  let picked = null;
  const notes = new M.Notes({
    files,
    folders: M.fakeFolders(files, join(data, "..", "notes-sync-shared")),
    storage: { get: async (k) => structuredClone(storage.get(k)), set: async (k, v) => void storage.set(k, structuredClone(v)) },
    setting: () => "",
    post: hub.post,
    openPage: async () => {},
    openUrl: async () => {},
    store: { debounceMs: 20, rescanMs: 60_000 },
    pickFiles: async () => (picked ? [picked] : []),
  });
  hub.attach(notes);
  cleanups.push(() => notes.stop());
  await notes.start();
  const ws = notes.workspaces()[0].id;
  const run = async (zip, name = "Export.zip") => {
    writeFileSync(join(zips, name), zip);
    picked = { id: "pzipsync00001", name, size: zip.length };
    const started = await notes.call("importStart", { workspace: ws, source: "notion", pick: "file" });
    const job = await until(async () => {
      const j = await notes.call("importStatus", { job: started.job });
      return ["done", "failed", "cancelled"].includes(j.state) ? j : null;
    }, 20_000, "zip import");
    assert.equal(job.state, "done", job.error);
    return job;
  };
  const tree = () => notes.tree(notes.spaces.get(ws));
  const doc = (page) => notes.docOf(notes.spaces.get(ws), `p-${page}`);
  return { notes, ws, run, tree, doc, reads };
}

const imported = (tree) => {
  const roots = new Set(Object.values(tree.getMap("imports").toJSON()).flatMap((r) => r.roots ?? []));
  const pages = model.allPages(tree);
  const byId = new Map(pages.map((p) => [p.id, p]));
  const inside = (p) => {
    for (let at = p, depth = 0; at && depth < 64; at = byId.get(at.parent), depth++) if (roots.has(at.id)) return true;
    return false;
  };
  return pages.filter(inside);
};
const live = (tree) => imported(tree).filter((p) => !p.archivedAt);
const byTitle = (tree, title) => {
  const found = live(tree).filter((p) => p.title === title);
  assert.equal(found.length, 1, `one live page titled ${title}`);
  return found[0];
};

test("Notion zip pages take ids from the Notion ids in their file names, with the export folder left out", () => {
  assert.equal(M.notionStableKey("Export-1e9c5325-aaba-40af-b957-12645ffcadbd/Home d796c5d6364e47189085506d5782b588"), "d796c5d6364e47189085506d5782b588");
  assert.equal(M.notionStableKey("Home D796C5D6364E47189085506D5782B588/Sub page 0123456789abcdef0123456789abcdef"), "0123456789abcdef0123456789abcdef");
  assert.equal(M.notionStableKey("Export-1e9c5325-aaba-40af-b957-12645ffcadbd/Tasks 22222222222222222222222222222222/#row2"), "22222222222222222222222222222222:row2");
  assert.equal(M.notionStableKey("Export-1e9c5325-aaba-40af-b957-12645ffcadbd/Loose notes"), "path:Loose notes");
  assert.notEqual(M.syncedId("ws0000000001", "abc"), M.syncedId("ws0000000002", "abc"), "ids are scoped to the workspace");
  assert.match(M.syncedId("ws0000000001", "abc"), /^[0-9a-f]{12}$/);
});

test("importing the same Notion zip again brings it in as a separate set of pages and never touches the first", async () => {
  const n = await notesWith();
  const warned = [];
  const original = console.warn;
  console.warn = (...args) => warned.push(String(args[0]));
  let first;
  try {
    first = await n.run(zipOf(exportFiles("Export-aaaaaaaa-0000-4000-8000-000000000001")));
  } finally {
    console.warn = original;
  }
  assert.deepEqual(warned.filter((w) => /Yjs/.test(w)), []);
  const t1 = await n.tree();
  const before = live(t1);
  const root = before.find((p) => p.id === first.root);
  const workspace = byTitle(t1, "Workspace");
  const tasks = byTitle(t1, "Tasks");
  const spec = byTitle(t1, "Write spec");
  const propIds = D.readSchema(await n.doc(tasks.id)).map((p) => p.id);
  const imports = Object.entries(t1.getMap("imports").toJSON());
  assert.equal(imports.length, 1);
  assert.ok(imports[0][0].startsWith(M.SYNCED_EXPORT_PREFIX));
  assert.equal(workspace.id, M.syncedId(n.ws, "0123456789abcdef0123456789abcdef"));

  const specDoc = await n.doc(spec.id);
  const changes = [];
  specDoc.on("update", () => changes.push("spec"));
  const second = await n.run(zipOf(exportFiles("Export-bbbbbbbb-0000-4000-8000-000000000002")), "Export again.zip");
  const t2 = await n.tree();
  assert.notEqual(second.root, first.root, "the second import gets its own top page");
  assert.equal(model.getPage(t2, second.root).title, "Notion import (2)");
  assert.equal(model.getPage(t2, first.root).title, root.title, "the first import's top page is untouched");
  for (const p of before) assert.deepEqual(model.getPage(t2, p.id), p, `${p.title} is untouched`);
  assert.deepEqual(changes, [], "the first import's pages get no edits");
  assert.deepEqual(D.readSchema(await n.doc(tasks.id)).map((p) => p.id), propIds);
  assert.equal(Object.keys(t2.getMap("imports").toJSON()).length, 2);
  const seconds = model.allPages(t2).filter((p) => p.title === "Write spec" && !p.archivedAt);
  assert.equal(seconds.length, 2, "the second import brings its own copy");
});

