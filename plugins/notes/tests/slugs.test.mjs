import { test } from "node:test";
import assert from "node:assert/strict";
import { load } from "./support/build.mjs";

const M = await load();
const { Y, model, slugs, parseRoute } = M;

const add = (tree, title, now, extra = {}) => model.createPage(tree, { parent: "", kind: "page", title, by: "d1", now, ...extra });

test("titles become lowercase, hyphenated slugs without punctuation", () => {
  assert.equal(slugs.titleSlug("Meeting Notes"), "meeting-notes");
  assert.equal(slugs.titleSlug("  Crème brûlée: a recipe!  "), "creme-brulee-a-recipe");
  assert.equal(slugs.titleSlug("Don’t panic — it's fine"), "dont-panic-its-fine");
  assert.equal(slugs.titleSlug("Q3 / 2026 plan?"), "q3-2026-plan");
  assert.equal(slugs.titleSlug("🚀"), "untitled");
  assert.equal(slugs.titleSlug(""), "untitled");
  assert.equal(slugs.titleSlug("日本語"), "untitled");
  const long = slugs.titleSlug("word ".repeat(40));
  assert.ok(long.length <= 60 && !long.endsWith("-"));
});

test("duplicates get -2, -3 in creation order, whatever order the pages arrive in", () => {
  const entries = [
    { id: "aaaaaaaaaaa3", title: "Meeting notes", createdAt: 30 },
    { id: "aaaaaaaaaaa1", title: "Meeting notes", createdAt: 10 },
    { id: "aaaaaaaaaaa2", title: "meeting   NOTES!", createdAt: 20 },
    { id: "bbbbbbbbbbb1", title: "", createdAt: 5 },
    { id: "bbbbbbbbbbb2", title: "  ", createdAt: 6 },
    { id: "bbbbbbbbbbb3", title: "Untitled", createdAt: 7 },
  ];
  const expected = { aaaaaaaaaaa1: "meeting-notes", aaaaaaaaaaa2: "meeting-notes-2", aaaaaaaaaaa3: "meeting-notes-3", bbbbbbbbbbb1: "untitled", bbbbbbbbbbb2: "untitled-2", bbbbbbbbbbb3: "untitled-3" };
  assert.deepEqual(Object.fromEntries(slugs.assignSlugs(entries)), expected);
  assert.deepEqual(Object.fromEntries(slugs.assignSlugs([...entries].reverse())), expected);
  const tied = [
    { id: "cccccccccc02", title: "Same", createdAt: 1 },
    { id: "cccccccccc01", title: "Same", createdAt: 1 },
  ];
  assert.deepEqual(Object.fromEntries(slugs.assignSlugs(tied)), { cccccccccc01: "same", cccccccccc02: "same-2" });
});

test("a title that already looks like a numbered duplicate keeps its own slug", () => {
  const out = slugs.assignSlugs([
    { id: "dddddddddd01", title: "Plan", createdAt: 1 },
    { id: "dddddddddd02", title: "Plan", createdAt: 2 },
    { id: "dddddddddd03", title: "Plan 2", createdAt: 3 },
  ]);
  assert.equal(out.get("dddddddddd03"), "plan-2");
  assert.equal(out.get("dddddddddd02"), "plan-3");
  assert.equal(new Set(out.values()).size, 3);
});

test("live pages claim a slug before trashed ones", () => {
  const out = slugs.assignSlugs([
    { id: "eeeeeeeeee01", title: "Roadmap", createdAt: 1, archived: true },
    { id: "eeeeeeeeee02", title: "Roadmap", createdAt: 2 },
  ]);
  assert.equal(out.get("eeeeeeeeee02"), "roadmap");
  assert.equal(out.get("eeeeeeeeee01"), "roadmap-2");
});

test("reserved routes and id-shaped titles never become a bare slug", () => {
  const titles = ["Settings", "Trash", "Home", "Search", "Import", "New", "0123456789ab"];
  const out = slugs.assignSlugs(titles.map((title, i) => ({ id: `ffffffffff0${i}`, title, createdAt: i })));
  assert.deepEqual([...out.values()], ["settings-2", "trash-2", "home-2", "search-2", "import-2", "new-2", "0123456789ab-2"]);
  for (const reserved of slugs.RESERVED_ROUTES) assert.ok(![...out.values()].includes(reserved));
  const index = new slugs.PageSlugs().load(titles.map((title, i) => ({ id: `ffffffffff0${i}`, title, createdAt: i })));
  for (const route of ["/settings", "/trash", "/home", "/search?q=x"]) {
    assert.equal(index.resolve(route), null);
    assert.equal(parseRoute(route, (p) => index.resolve(p)).kind === "page", false);
  }
  assert.equal(index.resolve("/settings-2"), "ffffffffff00");
  assert.deepEqual(parseRoute("/settings-2?v=board", (p) => index.resolve(p)), { kind: "page", page: "ffffffffff00", block: null, view: "board", peek: null });
});

test("paths resolve by slug, case and percent-encoding aside, and by page id for old links", () => {
  const index = new slugs.PageSlugs().load([
    { id: "0a0a0a0a0a01", title: "Meeting notes", createdAt: 1 },
    { id: "0a0a0a0a0a02", title: "Meeting notes", createdAt: 2 },
  ]);
  assert.equal(index.pathOf("0a0a0a0a0a01"), "/meeting-notes");
  assert.equal(index.pathOf("0a0a0a0a0a02"), "/meeting-notes-2");
  assert.equal(index.pathOf("0a0a0a0a0a99"), "/0a0a0a0a0a99");
  assert.equal(index.resolve("/meeting-notes-2?block=b1"), "0a0a0a0a0a02");
  assert.equal(index.resolve("/Meeting-Notes"), "0a0a0a0a0a01");
  assert.equal(index.resolve("/meeting%2Dnotes"), "0a0a0a0a0a01");
  assert.equal(index.resolve("/0a0a0a0a0a02"), "0a0a0a0a0a02");
  assert.equal(index.resolve("/Meeting-notes-0a0a0a0a0a02"), "0a0a0a0a0a02");
  assert.equal(index.resolve("/Anything-0a0a0a0a0a01?v=x"), "0a0a0a0a0a01");
  assert.equal(index.resolve("/0b0b0b0b0b0b"), "0b0b0b0b0b0b");
  assert.equal(index.resolve("/nothing-here"), null);
  assert.equal(index.resolve("/"), null);
  assert.equal(index.resolve("/%E0%A4%A"), null);
});

test("renaming moves the slug, keeps the old one as an alias, and frees it for a new owner", () => {
  const tree = new Y.Doc();
  const a = add(tree, "Draft", 1);
  const b = add(tree, "Draft", 2);
  const index = new slugs.PageSlugs().refresh([tree]);
  assert.equal(index.pathOf(a), "/draft");
  assert.equal(index.pathOf(b), "/draft-2");
  assert.equal(index.refresh([tree]), index);
  model.updatePage(tree, a, { title: "Launch plan" }, "d1");
  index.refresh([tree]);
  assert.equal(index.pathOf(a), "/launch-plan");
  assert.equal(index.pathOf(b), "/draft");
  assert.equal(index.resolve("/launch-plan"), a);
  assert.equal(index.resolve("/draft"), b);
  assert.equal(index.resolve("/draft-2"), b);
  assert.equal(index.resolve(`/${a}`), a);
  model.updatePage(tree, b, { title: "Notes" }, "d1");
  index.refresh([tree]);
  assert.equal(index.resolve("/draft"), b);
  assert.equal(index.resolve("/draft-2"), b);
  const c = add(tree, "Draft", 3);
  index.refresh([tree]);
  assert.equal(index.resolve("/draft"), c);
});

test("pages across workspaces share one namespace, a shared page counts once and deleted pages free their slug", () => {
  const home = new Y.Doc();
  const shared = new Y.Doc();
  const mine = add(home, "Plan", 1);
  const sharedId = add(shared, "Plan", 2);
  add(home, "Plan", 2, { id: sharedId });
  home.transact(() => {
    const entry = model.pagesOf(home).get(sharedId);
    entry.set("sharedIn", "ws-share");
    entry.set("title", "Plan (link)");
  });
  const index = new slugs.PageSlugs().refresh([home, shared]);
  assert.equal(index.pathOf(mine), "/plan");
  assert.equal(index.pathOf(sharedId), "/plan-2");
  const onlyLink = new slugs.PageSlugs().refresh([home]);
  assert.equal(onlyLink.pathOf(sharedId), "/plan-link");
  model.deletePage(home, mine, "d1");
  index.refresh([home, shared]);
  assert.equal(index.pathOf(sharedId), "/plan");
  assert.equal(index.has(mine), false);
});
