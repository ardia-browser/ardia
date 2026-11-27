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
