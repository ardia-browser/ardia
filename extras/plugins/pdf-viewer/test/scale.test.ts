import { test } from "node:test";
import assert from "node:assert/strict";

import { RpcError } from "../src/client.ts";
import { computeLayout, pageAt, planTiles, range } from "../src/layout.ts";
import { addMatches, firstMatchFrom, matchesOn } from "../src/matches.ts";
import { TILE_CACHE, TILE_CACHE_BYTES, THUMB_WORKERS, Registry } from "../src/store.ts";
import type { LiveZoom, Services } from "../src/store.ts";
import { TileMap, groupByPage, trimOldest } from "../src/tiles.ts";
import type { FindMatch, Tile } from "../src/types.ts";

const PAGES = 5364;
const SIZES = Array.from({ length: PAGES }, (_, page) => ({ w: 612, h: page % 97 ? 792 : 1008 }));
const turn = async () => {
  for (let i = 0; i < 6; i++) await new Promise((done) => setImmediate(done));
};

type Call = { method: string; params: Record<string, unknown> };
type Job = { key: string; page: number; preview: boolean; scaleQ: number; col: number; row: number };

async function manual(answers: Record<string, (params: Record<string, unknown>) => unknown> = {}) {
  const calls: Call[] = [];
  let hear: (event: unknown) => void = () => {};
  let found: (event: unknown) => void = () => {};
  let clock = 0;
  let next = 1;
  const timers = new Map<number, { at: number; run: () => void }>();
  const removed: Array<{ path: string; done: boolean }> = [];
  const drawnEarly: string[] = [];
  const engine = {
    onTile: (listener: typeof hear) => ((hear = listener), () => true),
    onFind: (listener: typeof found) => ((found = listener), () => true),
    onRestart: () => () => true,
    request: async (method: string, params: Record<string, unknown> = {}) => {
      if (method === "renderTiles" && (params.jobs as Job[]).length) drawnEarly.push(...removed.filter((entry) => !entry.done).map((entry) => entry.path));
      calls.push({ method, params });
      if (answers[method]) return answers[method](params);
      if (method === "open") return { docId: "d1", pages: SIZES.map(({ w, h }) => [w, h]) };
      return {};
    },
  };
  const services = {
    engine,
    stagingPath: async (name: string) => name,
    remove: async (path: string) => {
      const entry = { path, done: false };
      removed.push(entry);
      await new Promise((done) => setImmediate(done));
      entry.done = true;
    },
    readPref: async () => null,
    writePref: async () => {},
    defer: (run: () => void, ms: number) => {
      timers.set(next, { at: clock + ms, run });
      return next++;
    },
    cancel: (handle: number) => timers.delete(handle),
    now: () => clock,
    stillness: () => true,
  } as unknown as Services;
  const doc = new Registry(services).open("t", "file:///manual.pdf");
  const pass = async (ms: number) => {
    clock += ms;
    for (const [id, timer] of [...timers]) {
      if (timer.at > clock) continue;
      timers.delete(id);
      timer.run();
    }
    await turn();
  };
  const land = async () => {
    const last = calls.filter((call) => call.method === "renderTiles").at(-1);
    for (const job of (last?.params.jobs ?? []) as Job[]) hear({ docId: "d1", ...job, theme: "paper", path: `/c/d1-${job.key.replaceAll(":", "-")}.bmp`, solid: null, x: job.col * 512, y: job.row * 512, w: 512, h: 512, pw: 1224, ph: 1584, generation: last?.params.generation });
    await turn();
  };
  await turn();
  doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: 1000, viewportHeight: 760, scaleFactor: 2 });
  await pass(50);
  await land();
  return { doc, calls, removed, drawnEarly, pass, land, find: (event: unknown) => found(event), named: (method: string) => calls.filter((call) => call.method === method) };
}

test("laying out a changed zoom touches no page, however many there are", () => {
  let reads = 0;
  const watched = new Proxy(SIZES, { get: (list, key, self) => (typeof key === "string" && /^\d+$/.test(key) && reads++, Reflect.get(list, key, self)) });
  computeLayout(watched, 1, [1000, 760], 2);
  reads = 0;
  for (let i = 0; i < 100; i++) {
    const layout = computeLayout(watched, 1 + i / 100, [1000, 760], 2, { perRow: 1, cover: false, r2l: false, free: true });
    pageAt(layout, layout.height / 2);
    range(layout, layout.height / 2, layout.height / 2 + 760);
  }
  assert.ok(reads < 100, `${reads} page sizes read`);
});

test("a deep zoom asks for tiles around the view, never a whole page", () => {
  const layout = computeLayout(SIZES, 5, [1000, 760], 2);
  const plan = planTiles(layout, { x: 900, y: layout.top(2600) + 1200 }, [1000, 760]);
  assert.ok(plan.jobs.length < 80, `${plan.jobs.length}`);
  assert.ok(plan.jobs.filter((job) => job.preview).every((job) => job.scaleQ <= 1.5 * 256));
});

test("tiles are found by page and let go oldest first, with each file released once", () => {
  const tiles = new TileMap();
  const tile = (page: number, path: string | null) => ({ page, path, w: 512, h: 512 }) as Tile;
  for (let i = 0; i < 10; i++) tiles.set(`${i}`, tile(i % 2, `/f${i}`));
  tiles.set("copy", tile(5, "/f0"));
  assert.equal(tiles.on(0).size, 5);
  assert.equal(tiles.bytes, 11 * 512 * 512 * 4);
  tiles.touch(["1"]);
  tiles.trim({ count: 9, bytes: Infinity }, (kept) => kept.path === "/f2");
  assert.deepEqual([tiles.has("0"), tiles.has("1"), tiles.has("2"), tiles.has("3")], [false, true, true, false]);
  assert.deepEqual(tiles.takeLoose(1), ["/f3"], "a file another tile still shows stays");
  assert.deepEqual(tiles.takeLoose(1), []);
  tiles.clear();
  assert.deepEqual([tiles.bytes, tiles.on(0).size, tiles.takeLoose(1).length], [0, 0, 9]);
  const map = new Map([[1, "a"], [2, "b"], [3, "c"]]);
  assert.deepEqual([trimOldest(map, 1, (key) => key === 1), [...map.keys()]], [["b", "c"], [1]]);
  assert.deepEqual([...groupByPage([{ page: 3 }, { page: 1 }, { page: 3 }])].map(([page, list]) => [page, list.length]), [[3, 2], [1, 1]]);
});

test("matches stay in page order whatever order they come in, and the chosen one stays chosen", () => {
  const match = (page: number, index: number): FindMatch => ({ page, index, snippet: "", rects: [] });
  const all = Array.from({ length: 900 }, (_, at) => match(Math.floor(at / 3), at % 3));
  const matches: FindMatch[] = [];
  let active = addMatches(matches, all.slice(600), 4);
  const chosen = matches[active];
  active = addMatches(matches, all.slice(0, 300), active);
  active = addMatches(matches, all.slice(300, 600), active);
  assert.deepEqual(matches, all);
  assert.equal(matches[active], chosen);
  assert.equal(firstMatchFrom(matches, 100), 300);
  assert.deepEqual(matchesOn(matches, 7), all.slice(21, 24));
  assert.deepEqual(matchesOn(matches, 7000), []);
});

test("scrubbing across the whole document keeps memory flat and hands files back", async () => {
  const { doc, pass, land, named } = await manual();
  for (let i = 0; i < 160; i++) {
    doc.goToPage(Math.round((i / 159) * (PAGES - 1)));
    await pass(30);
    await land();
    assert.ok(doc.tiles.size <= TILE_CACHE && doc.tiles.bytes <= TILE_CACHE_BYTES, `${doc.tiles.size}`);
  }
  await pass(50);
  assert.ok(doc.links.size < 300);
  const dropped = named("dropTiles").flatMap((call) => call.params.names as string[]);
  assert.ok(dropped.length > 500);
  assert.equal(new Set(dropped).size, dropped.length);
  const shown = new Set([...doc.tiles.values()].map((tile) => tile.path?.split("/").pop()));
  assert.ok(dropped.every((name) => !shown.has(name)), "a file on screen is never deleted");
});

test("an engine that can't drop files has them removed for it, before anything else is drawn", async () => {
  const { doc, pass, land, named, removed, drawnEarly, calls } = await manual({ dropTiles: () => { throw new RpcError(-32601, "unknown method"); } });
  for (let i = 0; i < 120; i++) {
    doc.goToPage(i * 44);
    await pass(30);
    await land();
  }
  assert.equal(named("dropTiles").length, 1, "it's asked once");
  assert.ok(removed.length > 300);
  const shown = new Set([...doc.tiles.values()].map((tile) => tile.path));
  assert.ok(removed.every((entry) => !shown.has(entry.path)));
  assert.ok(removed.every((entry) => entry.done), "every removal ended");
  assert.deepEqual(drawnEarly, [], "nothing is drawn while files are going");
  assert.ok(calls.length > 100);
});

test("no file is deleted while tiles are still on their way", async () => {
  const { doc, pass, land, named } = await manual();
  for (let i = 0; i < 60; i++) {
    doc.goToPage(i * 80);
    await pass(30);
    await land();
  }
  doc.goToPage(4000);
  await pass(30);
  const before = named("dropTiles").length;
  for (let i = 0; i < 20; i++) {
    doc.goToPage(i * 80);
    await pass(30);
  }
  assert.equal(named("dropTiles").length, before);
});

test("thumbnails passed by are never drawn, and few are asked for at once", async () => {
  const waiting: Array<() => void> = [];
  const { doc, named } = await manual({ renderThumbnail: () => new Promise((done) => waiting.push(() => done({ path: "/t.bmp", w: 1, h: 1 }))) });
  for (let at = 0; at < PAGES - 8; at += 40) {
    for (let page = at; page < at + 8; page++) doc.needThumb(page);
    await turn();
  }
  assert.equal(named("renderThumbnail").length, THUMB_WORKERS);
  while (waiting.length) {
    waiting.shift()?.();
    await turn();
  }
  const pages = named("renderThumbnail").map((call) => call.params.page as number);
  assert.equal(pages.length, THUMB_WORKERS + 8);
  assert.ok(pages.slice(THUMB_WORKERS).every((page) => page > PAGES - 60), "only the last view is drawn");
});

test("a new query stops the search it replaces", async () => {
  const { doc, pass, find, named } = await manual({ find: (params) => ({ searchId: params.searchId }) });
  doc.openFind();
  doc.setQuery("the");
  await pass(200);
  const { searchId } = doc.find;
  find({ docId: "d1", searchId, page: 0, matches: [{ page: 0, index: 0, snippet: "", rects: [] }], scanned: 1, total: PAGES, done: false });
  doc.setQuery("them");
  assert.equal(named("cancelFind").length, 1);
  find({ docId: "d1", searchId, page: 1, matches: [{ page: 1, index: 1, snippet: "", rects: [] }], scanned: 2, total: PAGES, done: false });
  await pass(200);
  assert.equal(doc.find.matches.length, 0);
  assert.equal(named("find").length, 2);
});

test("a live pinch keeps the point under the fingers and draws once a frame", async () => {
  const { doc, pass, named } = await manual();
  doc.goToPage(2600);
  await pass(50);
  const asked = named("renderTiles").length;
  const start = doc.layout();
  const at = { x: 400, y: 300 };
  const zoomed = (gesture: number, scale: number, phase = "moved"): LiveZoom => ({ gesture, scale, localX: at.x, localY: at.y, phase });
  const under = () => {
    const layout = doc.layout();
    return { x: (doc.scroll.x + at.x - layout.left(2600)) / layout.zoom, y: (doc.scroll.y + at.y - layout.top(2600)) / layout.zoom };
  };
  const before = under();
  assert.deepEqual(doc.zoomAnswer, { gesture: 0, scale: 1 });
  let scale = 1;
  for (let i = 0; i < 40; i++) {
    const { version } = doc;
    for (let k = 0; k < 4; k++) doc.liveZoom(zoomed(7, (scale *= i < 20 ? 1.01 : 0.985)));
    assert.equal(doc.version, version, "deltas in one frame wait for it");
    await pass(8);
    assert.deepEqual(doc.zoomAnswer, { gesture: 7, scale });
    assert.ok(Math.abs(doc.layout().zoom - start.zoom * scale) < 1e-9);
    const now = under();
    assert.ok(Math.abs(now.y - before.y) * doc.layout().zoom < 1, `${now.y} drifted from ${before.y}`);
  }
  assert.ok(named("renderTiles").length - asked <= 4, "nothing sharp is drawn while the fingers move");
  doc.liveZoom(zoomed(7, scale, "ended"));
  assert.equal(doc.isZooming(), false);
  assert.ok(Math.abs(under().y - before.y) * doc.layout().zoom < 2);
  doc.liveZoom(zoomed(7, scale * 1.1));
  await pass(8);
  assert.ok(Math.abs(doc.layout().zoom / start.zoom - scale * 1.1) < 0.02, "the same pinch can go on after it settled");
});

test("a pinch stops at the smallest and largest zoom, and starting one drops unfinished tiles", async () => {
  const { doc, pass, named } = await manual();
  doc.goToPage(3000);
  await pass(50);
  doc.liveZoom({ gesture: 1, scale: 1.01, localX: 10, localY: 10, phase: "started" });
  assert.deepEqual(named("renderTiles").at(-1)?.params.jobs, []);
  const { min, max } = doc.zoomRange();
  doc.liveZoom({ gesture: 1, scale: max * 10, localX: 10, localY: 10, phase: "moved" });
  await pass(8);
  assert.ok(Math.abs(doc.layout().zoom - 16) < 1e-6);
  doc.liveZoom({ gesture: 1, scale: min / 10, localX: 10, localY: 10, phase: "ended" });
  assert.ok(Math.abs(doc.layout().zoom - 0.1) < 0.01);
  doc.liveZoom({ gesture: 2, scale: Number.NaN, localX: 0, localY: 0, phase: "moved" });
  assert.equal(doc.isZooming(), false);
});

test("Read asks for the pages around the reader, not the document", async () => {
  const flow = (params: Record<string, unknown>) => ({ blocks: ((params.pages as number[]) ?? []).map((page) => ({ kind: "paragraph", page, text: `words on ${page} `.repeat(80) })) });
  const { doc, named } = await manual({ flow });
  doc.goToPage(2600);
  await doc.setMode("read");
  await turn();
  const asked = named("flow").flatMap((call) => call.params.pages as number[]);
  assert.ok(asked.includes(2600) && asked.length <= 48 && new Set(asked).size === asked.length, `${asked.length}`);
  assert.ok(doc.readRun.first <= 2600 && doc.readRun.end - doc.readRun.first < 10);
  doc.goToPage(5);
  await turn();
  assert.ok(doc.readRun.first <= 5 && doc.readRun.end > 5);
});
