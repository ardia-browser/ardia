import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { resolveObjectURL } from "node:buffer";
import { load, until } from "./support/build.mjs";
import { memorySink } from "./support/importWorld.mjs";

const M = await load();
const { model } = M;

const enc = (s) => new TextEncoder().encode(s);

test("1: a stored SVG is never a same-origin document, and only safe types keep their type when opened", async () => {
  const svg = enc('<svg xmlns="http://www.w3.org/2000/svg" onload="opener.ardia.call()"><rect/></svg>');
  const url = M.fileObjectUrl(svg, "image/svg+xml");
  assert.match(url, /^data:image\/svg\+xml;base64,/, "an SVG becomes a data: URL, which has no origin to run in");
  assert.equal(Buffer.from(url.split(",")[1], "base64").toString(), new TextDecoder().decode(svg));
  for (const type of ["text/html", "application/xhtml+xml", "text/xml", "application/xml", "text/markdown", "application/json", "text/csv", "", "text/html; charset=utf-8"]) {
    const blobUrl = M.fileObjectUrl(enc("<script>opener.ardia</script>"), type);
    assert.match(blobUrl, /^blob:/);
    assert.equal(resolveObjectURL(blobUrl).type, "application/octet-stream", `${type || "no type"} opens as a download`);
    URL.revokeObjectURL(blobUrl);
  }
  for (const type of ["image/png", "image/jpeg", "application/pdf", "video/mp4", "audio/mpeg", "text/plain"]) {
    const blobUrl = M.fileObjectUrl(enc("x"), type);
    assert.equal(resolveObjectURL(blobUrl).type, type);
    URL.revokeObjectURL(blobUrl);
  }
  assert.equal(M.inertType("IMAGE/PNG"), "image/png");
});

function importWorld({ settle } = {}) {
  const storage = new Map();
  const s = memorySink();
  if (settle) s.sink.settle = settle;
  const imports = new M.Imports({
    host: {
      files: M.nodeFiles({ data: mkdtempSync(join(tmpdir(), "notes-review14-")) }),
      folders: null,
      storage: { get: async (k) => (storage.has(k) ? structuredClone(storage.get(k)) : undefined), set: async (k, v) => void storage.set(k, structuredClone(v)) },
      appleNotes: { request: async () => true, folders: async () => [], notes: async () => ({ total: 0, notes: [] }) },
    },
    now: () => Date.now(),
    log: () => {},
    target: async () => s.sink,
    opened: () => {},
  });
  return { storage, s, imports };
}

test("2a: a finished import clears its journal before it waits for the disk, so quitting then never trashes it", async () => {
  const w = importWorld({ settle: () => new Promise(() => {}) });
  const { job } = await w.imports.start("wsyyyyyyyyyy", "apple-notes", "app");
  await until(() => w.imports.status(job)?.state === "done", 5000, "the import is done");
  await until(() => w.storage.get(`importRunning.${job}`) === null, 5000, "the journal is cleared while the disk is still settling");
  assert.deepEqual(w.storage.get("importRunning.index"), []);
});

test("2b: recovery never trashes a root that a finished import recorded", async () => {
  const w = importWorld();
  const root = model.createPage(w.s.tree, { id: "aaaaaaaaaaaa", parent: "", kind: "page", title: "Notion import", by: "tester", now: 5 });
  const half = model.createPage(w.s.tree, { id: "bbbbbbbbbbbb", parent: "", kind: "page", title: "Half", by: "tester", now: 5 });
  M.recordImport(w.s.tree, { id: "notion-space", source: "notion", at: 6, roots: [root], pages: [root], by: "tester" });
  const id = "abcdefabcdef";
  w.storage.set("importRunning.index", [id]);
  w.storage.set(`importRunning.${id}`, { id, source: "notion", workspace: "ws1", root: null, title: "Notion import", startedAt: 1, rootChunks: 1 });
  w.storage.set(`importRunning.${id}.roots.0`, [root, half]);
  await w.imports.recover();
  assert.equal(model.getPage(w.s.tree, root).archivedAt, 0, "the finished import stays");
  assert.ok(model.getPage(w.s.tree, half).archivedAt > 0, "what only the journal names still goes to the trash");
  assert.equal(w.storage.get(`importRunning.${id}`), null);
});

test("2c: the title fallback never trashes a page a finished import recorded", async () => {
  const w = importWorld();
  const root = model.createPage(w.s.tree, { id: "aaaaaaaaaaaa", parent: "", kind: "page", title: "Notion import", by: "tester", now: 5 });
  M.recordImport(w.s.tree, { id: "notion-space", source: "notion", at: 6, roots: [root], pages: [root], by: "tester" });
  const id = "abcdefabcdef";
  w.storage.set("importRunning.index", [id]);
  w.storage.set(`importRunning.${id}`, { id, source: "notion", workspace: "ws1", root: null, title: "Notion import", startedAt: 1, rootChunks: 0 });
  await w.imports.recover();
  assert.equal(model.getPage(w.s.tree, root).archivedAt, 0);
});

for (const [what, open, close] of [
  ["aside", "<aside>\n", "</aside>\n"],
  ["details", "<details><summary>s</summary>\n", "</details>\n"],
]) {
  test(`4: thousands of nested ${what} blocks in Markdown stop at the depth limit instead of overflowing the stack`, () => {
    const n = 3000;
    const source = open.repeat(n) + "deep\n" + close.repeat(n);
    const blocks = M.parseMarkdown(source);
    assert.ok(Array.isArray(blocks));
    let depth = 0;
    const walk = (bs, d) => {
      for (const b of bs) {
        depth = Math.max(depth, d);
        walk(b.children ?? [], d + 1);
      }
    };
    walk(blocks, 1);
    assert.ok(depth <= 30, `nesting stops near the limit (got ${depth})`);
  });
}
