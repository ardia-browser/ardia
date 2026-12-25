import { test } from "node:test";
import assert from "node:assert/strict";

import { HttpStatusError } from "../src/download.ts";
import type { DownloadWatch } from "../src/download.ts";
import { ERROR_BAD_PASSWORD, ERROR_PASSWORD, RpcError } from "../src/client.ts";
import type { FindProgress, TileEvent } from "../src/client.ts";
import { SIDEBAR_COVER, DEFAULT_PREFS, HIGHLIGHT_COLORS, Registry, TOP_INSET, buildSignature, emptyFind, hashText, mergePrefs, mergeSignatures, sharedRegistry } from "../src/store.ts";
import { MAX_SPAN, pageRect, toPage } from "../src/layout.ts";
import { pageGaps } from "../src/gaps.ts";
import type { DocumentStore, Engine, Services } from "../src/store.ts";
import type { Tool } from "../src/types.ts";
import { BAR } from "../src/ui/tokens.ts";

type Call = { method: string; params: Record<string, unknown> };
type Handler = (params: Record<string, unknown>, calls: Call[]) => unknown;

const settle = async () => {
  for (let i = 0; i < 8; i++) await new Promise((done) => setImmediate(done));
};

const LETTER = [612, 792];

const opOf = (call: Call | undefined): Record<string, unknown> => (call?.params.op ?? {}) as Record<string, unknown>;
const opIn = (params: Record<string, unknown>): Record<string, unknown> => (params.op ?? {}) as Record<string, unknown>;

function fakeEngine(handlers: Record<string, Handler> = {}) {
  const calls: Call[] = [];
  const tiles = new Set<(event: TileEvent) => void>();
  const finds = new Set<(event: FindProgress) => void>();
  const restarts = new Set<() => void>();
  const all: Record<string, Handler> = {
    open: () => ({ docId: "d1", pages: [LETTER, LETTER, LETTER], title: "Paper" }),
    annots: () => ({ annots: [] }),
    links: () => ({ links: [] }),
    edit: (params) => ({ changed: typeof opIn(params).page === "number" ? [opIn(params).page] : [], dirty: true, canUndo: true, canRedo: false }),
    ...handlers,
  };
  const engine: Engine = {
    request: async <T>(method: string, params: Record<string, unknown> = {}) => {
      calls.push({ method, params });
      const handler = all[method];
      return (handler ? await handler(params, calls) : null) as T;
    },
    onTile: (listener) => {
      tiles.add(listener);
      return () => tiles.delete(listener);
    },
    onFind: (listener) => {
      finds.add(listener);
      return () => finds.delete(listener);
    },
    onRestart: (listener) => {
      restarts.add(listener);
      return () => restarts.delete(listener);
    },
  };
  return {
    engine,
    calls,
    named: (method: string) => calls.filter((call) => call.method === method),
    tile: (event: Partial<TileEvent>) => tiles.forEach((listener) => listener(event as TileEvent)),
    find: (event: Partial<FindProgress>) => finds.forEach((listener) => listener(event as FindProgress)),
    restart: () => restarts.forEach((listener) => listener()),
  };
}

function fakeServices(engine: Engine, overrides: Partial<Services> = {}) {
  let next = 1;
  const queue = new Map<number, () => void>();
  const prefs = new Map<string, unknown>();
  const copied: string[] = [];
  const printed: string[] = [];
  const opened: string[] = [];
  const searched: Array<[string, string]> = [];
  const fetched: Array<{ url: string; path: string }> = [];
  const removed: string[] = [];
  const savePaths: Array<string | null> = [];
  let clock = 1000;
  const services: Services = {
    engine,
    download: async (url, path) => {
      fetched.push({ url, path });
    },
    stagingPath: async (name) => `/storage/documents/${name}`,
    remove: async (path) => {
      removed.push(path);
    },
    readPref: async (key) => prefs.get(key) ?? null,
    writePref: async (key, value) => {
      prefs.set(key, value);
    },
    copy: async (text) => {
      copied.push(text);
    },
    chooseSavePath: async () => (savePaths.length ? savePaths.shift() ?? null : null),
    print: async (path) => {
      printed.push(path);
    },
    openUrl: async (url) => {
      opened.push(url);
    },
    searchBeside: async (tabId, query) => {
      searched.push([tabId, query]);
    },
    defer: (run) => {
      const id = next++;
      queue.set(id, run);
      return id;
    },
    cancel: (handle) => {
      queue.delete(handle as number);
    },
    now: () => (clock += 10),
    stillness: () => true,
    ...overrides,
  };
  const flush = async () => {
    for (let round = 0; round < 20 && queue.size; round++) {
      const due = [...queue.values()];
      queue.clear();
      for (const run of due) run();
      await settle();
    }
  };
  return { services, flush, prefs, copied, printed, opened, searched, fetched, removed, savePaths, queue };
}

async function opened(url = "file:///Users/me/paper.pdf", handlers: Record<string, Handler> = {}, overrides: Partial<Services> = {}) {
  const fake = fakeEngine(handlers);
  const env = fakeServices(fake.engine, overrides);
  const registry = new Registry(env.services);
  const doc = registry.open("tab-1", url);
  await settle();
  await env.flush();
  return { fake, env, registry, doc };
}

function view(doc: DocumentStore, scrollTop = 0) {
  doc.setViewport({ scrollTop, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
}

test("a new window color redraws a page that matches the theme, and no other", async () => {
  let pane = "#40363aff";
  const { fake, env, registry, doc } = await opened("file:///Users/me/paper.pdf", {}, { themePane: () => pane, isDark: () => true });
  view(doc);
  await env.flush();
  assert.equal(fake.named("renderTiles").at(-1)?.params.paper, "#33252b");
  const asked = fake.named("renderTiles").length;
  pane = "#36403aff";
  registry.setThemeDark(true);
  await settle();
  assert.equal(fake.named("renderTiles").length, asked + 1, "it asks at once instead of waiting for the next plan");
  assert.equal(fake.named("renderTiles").at(-1)?.params.paper, "#25332b");
  registry.setThemeDark(true);
  await env.flush();
  assert.equal(fake.named("renderTiles").length, asked + 1);
  doc.setPaper("sepia");
  await settle();
  assert.equal(fake.named("renderTiles").at(-1)?.params.paper, undefined);
});

test("pages are on screen before a scroll of a whole window can reach them", async () => {
  const sizes = Array.from({ length: 200 }, () => LETTER);
  const { env, doc } = await opened("file:///Users/me/paper.pdf", { open: () => ({ docId: "d1", pageCount: 200, sizes }) });
  view(doc);
  await env.flush();
  const layout = doc.layout();
  for (const page of [0, 40, 199]) {
    const top = layout.top(page) + doc.inset - doc.scrollBase;
    view(doc, Math.max(0, top));
    const [from, to] = doc.mountedRange();
    const shows = (y: number) => {
      for (let at = from; at < to; at++) if (layout.top(at) <= y + 40 && layout.top(at) + pageRect(layout, at).h >= y - 40) return true;
      return y < layout.top(0) || y > layout.height - 60;
    };
    for (let y = doc.scroll.y - 700; y <= doc.scroll.y + 1400; y += 35) assert.ok(shows(y), `nothing is drawn at ${y} beside page ${page}`);
    assert.ok(to - from <= 12, `${to - from} pages at once`);
  }
});

test("an edit waiting its turn never lands in the PDF opened after it", async () => {
  let free = () => {};
  const { fake, env, doc } = await opened("file:///Users/me/paper.pdf", { edit: () => new Promise((done) => (free = () => done({ dirty: true, canUndo: true, canRedo: false, changed: [0], annotId: null }))) });
  view(doc);
  await env.flush();
  const first = doc.edit("note", { page: 0, id: "0:0", index: 0, contents: "a" }, [0]);
  const second = doc.edit("note", { page: 0, id: "0:0", index: 0, contents: "b" }, [0]);
  await settle();
  assert.equal(fake.named("edit").length, 1);
  (doc as unknown as { docId: string }).docId = "another";
  free();
  assert.deepEqual(await Promise.all([first, second]), [null, null]);
  assert.equal(fake.named("edit").length, 1);
});

test("saving or printing while text is being typed puts that text in the PDF first", async () => {
  for (const act of ["save", "print"] as const) {
    const { fake, env, doc } = await opened("file:///Users/me/paper.pdf", { edit: () => ({ dirty: true, canUndo: true, canRedo: false, changed: [0], annotId: "0:0" }) });
    view(doc);
    await env.flush();
    doc.draft = { kind: "text", page: 0, at: { x: 80, y: 80 }, text: "Signed off", caret: 10, anchor: 10, annotId: null } as never;
    await (act === "save" ? doc.save(false) : doc.print());
    const calls = fake.calls.filter(({ method }) => method === "edit" || method === "save").map(({ method }) => method);
    assert.deepEqual(calls, ["edit", "save"], act);
    assert.equal(opOf(fake.named("edit")[0]).text, "Signed off");
    assert.equal(doc.draft, null);
  }
});

test("when a delete fails, the ones waiting behind it never hit another note", async () => {
  let refuse = () => {};
  const annots = [0, 1, 2].map((index) => ({ id: `0:${index}`, index, page: 0, kind: "highlight", rects: [[72, 130 + index * 40, 200, 14]], color: "#ffd400", contents: `${index}` }));
  const { fake, env, doc } = await opened("file:///x/a.pdf", { annots: () => ({ annots }), edit: (_, calls) => (calls.filter(({ method }) => method === "edit").length > 1 ? {} : new Promise((_, no) => (refuse = () => no(new Error("no"))))) });
  view(doc);
  await env.flush();
  const first = doc.deleteAnnot("0:0");
  const second = doc.deleteAnnot("0:0");
  await settle();
  assert.equal(fake.named("edit").length, 1);
  refuse();
  await Promise.all([first, second]);
  assert.equal(fake.named("edit").length, 1, "its number may now belong to another note");
  assert.equal(doc.problem?.title, "Couldn't change the PDF");
});

test("nothing unfinished in one PDF follows the tab to the next", async () => {
  const { env, registry, doc } = await opened("file:///x/a.pdf");
  view(doc);
  await env.flush();
  const inside = doc as unknown as { hold: unknown; copying: boolean };
  Object.assign(inside, { copying: true, hold: doc.lifts.grip({ id: "0:0", page: 0, rect: { x: 0, y: 0, w: 9, h: 9 }, index: 0, image: false }, 0, 2) });
  doc.busy = "Working…";
  registry.open("tab-1", "file:///x/b.pdf");
  await settle();
  assert.deepEqual([inside.hold, doc.lifts.covers.length, inside.copying, doc.busy, doc.status], [null, 0, false, null, "ready"]);
});

test("a local PDF opens straight from its path and loads its notes", async () => {
  const { fake, doc } = await opened();
  assert.equal(doc.status, "ready");
  assert.equal(doc.name, "paper.pdf");
  assert.deepEqual(fake.named("open")[0].params, { path: "/Users/me/paper.pdf" });
  assert.equal(doc.sourcePath, "/Users/me/paper.pdf");
  assert.equal(doc.sizes.length, 3);
  assert.equal(doc.info?.title, "Paper");
  assert.equal(fake.named("annots").length, 1);
  assert.equal(doc.paper, DEFAULT_PREFS.paper);
});

test("a web PDF downloads its own copy, shows how much has arrived and opens it", async () => {
  const url = "https://example.com/a.pdf?x=1";
  const { env, doc } = await opened(url);
  assert.deepEqual(env.fetched, [{ url, path: `/storage/documents/${hashText(url)}-${hashText("tab-1")}-1.pdf` }]);
  assert.equal(doc.sourcePath, null);
  assert.equal(doc.status, "ready");
  let finish = () => {};
  let watch: DownloadWatch | null = null;
  const slow = await opened(url, {}, { download: (_url, _path, given) => new Promise<void>((done) => { watch = given; finish = done; }) });
  const { onBytes, wanted } = watch as unknown as DownloadWatch;
  onBytes(5_000_000);
  assert.deepEqual([slow.doc.status, slow.doc.received], ["loading", 5_000_000]);
  const first = finish;
  slow.registry.open("tab-1", "https://example.com/other.pdf");
  await settle();
  assert.equal(wanted(), false, "leaving the page lets the download stop");
  onBytes(9_000_000);
  assert.equal(slow.doc.received, 0);
  first();
  await settle();
  assert.equal(slow.doc.status, "loading", "the PDF that was left never opens");
  finish();
  await settle();
  assert.equal(slow.doc.url, "https://example.com/other.pdf");
});

test("a locked PDF asks for its password and says when it's wrong", async () => {
  const { fake, doc } = await opened("file:///x/locked.pdf", {
    open: (params) => {
      if (params.password === undefined) throw new RpcError(ERROR_PASSWORD, "Password required");
      if (params.password !== "secret") throw new RpcError(ERROR_BAD_PASSWORD, "Incorrect password");
      return { docId: "d9", pages: [LETTER] };
    },
  });
  assert.equal(doc.status, "password");
  assert.equal(doc.passwordWrong, false);
  await doc.submitPassword("nope");
  assert.equal(doc.status, "password");
  assert.equal(doc.passwordWrong, true);
  await doc.submitPassword("secret");
  assert.equal(doc.status, "ready");
  assert.equal(doc.docId, "d9");
  assert.equal(fake.named("open").at(-1)?.params.password, "secret");
});

test("cancelling the password leaves a document error with a retry", async () => {
  const { doc } = await opened("file:///x/locked.pdf", {
    open: () => {
      throw new RpcError(ERROR_PASSWORD, "Password required");
    },
  });
  doc.cancelPassword();
  assert.equal(doc.status, "error");
  assert.equal(doc.problem?.retry, true);
});

test("a PDF that can't open shows why, and Try again opens it again", async () => {
  let attempts = 0;
  const { doc } = await opened("file:///x/broken.pdf", {
    open: () => {
      attempts++;
      if (attempts === 1) throw new RpcError(-32603, "The file isn't a PDF.");
      return { docId: "d2", pages: [LETTER] };
    },
  });
  assert.equal(doc.status, "error");
  assert.equal(doc.problem?.title, "Couldn't open PDF");
  assert.equal(doc.problem?.message, "The file isn't a PDF.");
  await doc.retry();
  await settle();
  assert.equal(doc.status, "ready");
  assert.equal(doc.problem, null);
});

test("the first viewport fits the page and plans previews before sharp tiles", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  assert.ok(doc.zoom > 0.9 && doc.zoom <= 1.5);
  const [render] = fake.named("renderTiles");
  assert.ok(render);
  const tiles = render.params.jobs as Array<{ preview: boolean; key: string; page: number; theme: string }>;
  assert.equal(render.params.docId, "d1");
  assert.equal(render.params.theme, "paper");
  assert.equal(tiles[0].theme, "paper");
  assert.equal(typeof render.params.generation, "number");
  assert.equal(tiles[0].preview, true);
  assert.ok(tiles.some((tile) => !tile.preview));
  doc.schedulePlan();
  await env.flush();
  assert.equal(fake.named("renderTiles").length, 1, "an unchanged plan isn't sent twice");
});

type TileJobLike = { key: string; page: number; scaleQ: number; col: number; row: number; preview: boolean };

function land(fake: ReturnType<typeof fakeEngine>, doc: DocumentStore, page: number): void {
  const seen = new Set<string>();
  for (const call of fake.named("renderTiles")) {
    for (const job of call.params.jobs as TileJobLike[]) {
      if (job.page !== page || !job.key.startsWith(`${page}.${doc.rev(page)}:`) || doc.tiles.has(job.key) || seen.has(job.key)) continue;
      seen.add(job.key);
      fake.tile({ docId: "d1", key: job.key, page, scaleQ: job.scaleQ, col: job.col, row: job.row, preview: job.preview, theme: "paper", path: `/cache/${job.key}.png`, solid: null, x: job.col * 512, y: job.row * 512, w: 512, h: 512, pw: 1000, ph: 1000 });
    }
  }
}

function draw(doc: DocumentStore, y: number): void {
  doc.tool = "ink";
  const at = (x: number, pressed: boolean) => ({ page: 0, point: { x, y }, clickCount: 1, shift: false, pressed });
  doc.pointerDown(at(10, true));
  doc.pointerMove(at(40, true));
  doc.pointerUp(at(60, false));
}

test("the first page starts below the floating bar at every zoom", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  const bar = BAR.top + BAR.height;
  const top = () => pageRect(doc.layout(), 0).y - doc.scroll.y;
  for (const zoom of [() => doc.setZoomMode("fitPage"), () => doc.setZoomMode("fitWidth"), () => doc.zoomBy(1.5)]) {
    zoom();
    doc.scrollTo({ x: 0, y: -10_000 });
    assert.ok(top() >= bar, `${top()} is under a bar that ends at ${bar}`);
  }
});

test("tiles are kept only for the open document, theme and page revision", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  const tiles = fake.named("renderTiles")[0].params.jobs as Array<{ key: string; page: number; scaleQ: number; preview: boolean }>;
  const preview = tiles[0];
  const event = { docId: "d1", key: preview.key, page: preview.page, scaleQ: preview.scaleQ, col: 0, row: 0, preview: true, theme: "light", path: "/cache/p0.png", solid: null, x: 0, y: 0, w: 100, h: 100, pw: 100, ph: 100 };
  fake.tile(event);
  assert.equal(doc.previewFor(0)?.path, "/cache/p0.png");
  fake.tile({ ...event, key: "x", docId: "other" });
  fake.tile({ ...event, key: "y", theme: "dark" });
  fake.tile({ ...event, key: `0.7:${preview.scaleQ}:p` });
  assert.equal(doc.tiles.size, 1);
  await doc.markSelection("highlight");
  doc.selection = { page: 0, rects: [{ x: 1, y: 1, w: 5, h: 5 }], text: "hi", markdown: "hi", anchor: { x: 0, y: 0 }, focus: { x: 1, y: 1 } };
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  assert.equal(doc.previewFor(0)?.path, "/cache/p0.png", "an edited page keeps its previous pixels until the new revision lands");
  fake.tile({ ...event, path: "/cache/p0-late.png" });
  assert.equal(doc.previewFor(0)?.path, "/cache/p0.png", "a late render from before the edit is ignored");
  land(fake, doc, 0);
  assert.equal(doc.previewFor(0)?.path, "/cache/p0.png", "the old pixels stay on top while the new ones decode");
  await env.flush();
  assert.equal(doc.previewFor(0)?.path, `/cache/${doc.previewFor(0)?.key}.png`, "the new revision replaces the prior pixels");
  assert.ok([...doc.tiles.keys()].every((key) => key.startsWith(`0.${doc.rev(0)}:`)), "nothing from the prior revision is kept");
  doc.setPaper("sepia");
  await env.flush();
  assert.equal(fake.named("renderTiles").at(-1)?.params.theme, "sepia");
});

test("zoom steps, fits, cycles and leaves the grid when you zoom in", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  const start = doc.layout().zoom;
  doc.zoomStep(1);
  assert.ok(doc.layout().zoom > start);
  assert.equal(doc.zoomMode, "custom");
  doc.setZoomMode("fitPage");
  const fitPage = doc.layout().zoom;
  doc.setZoomMode("fitWidth");
  assert.ok(doc.layout().zoom > fitPage);
  doc.cycleZoom();
  assert.equal(doc.zoomMode, "fitPage");
  doc.cycleZoom();
  assert.equal(doc.zoomMode, "custom");
  assert.equal(doc.layout().zoom, 1);
  doc.cycleZoom();
  assert.equal(doc.zoomMode, "fitWidth");
  doc.setPerRow(4);
  assert.equal(doc.layout().arrange.perRow, 4);
  doc.zoomBy(1.5, { x: 100, y: 100 });
  assert.equal(doc.perRow, "auto");
  assert.equal(env.prefs.has("prefs"), true);
});

test("pinch zoom keeps the page point under the fingers", async () => {
  const { env, doc } = await opened();
  view(doc, 300);
  await env.flush();
  const anchor = { x: 400, y: 350 };
  const layoutBefore = doc.layout();
  const before = { x: (doc.scroll.x + anchor.x - layoutBefore.left(0)) / layoutBefore.zoom, y: (doc.scroll.y + anchor.y - layoutBefore.top(0)) / layoutBefore.zoom };
  doc.zoomBy(1.6, anchor);
  const layout = doc.layout();
  const after = { x: (doc.scroll.x + anchor.x - layout.left(0)) / layout.zoom, y: (doc.scroll.y + anchor.y - layout.top(0)) / layout.zoom };
  assert.ok(Math.abs(after.x - before.x) < 1 && Math.abs(after.y - before.y) < 1);
  assert.equal(doc.target.top, doc.scroll.y + doc.inset);
});

test("page navigation scrolls to pages and the scroll position sets the page", async () => {
  const { env, doc } = await opened("file:///x/a.pdf#page=3");
  view(doc);
  await env.flush();
  assert.equal(doc.page, 2, "the #page fragment opens there");
  const nonce = doc.target.nonce;
  doc.goToPage(0);
  assert.equal(doc.page, 0);
  assert.equal(doc.target.top, 0);
  assert.ok(doc.target.nonce > nonce);
  doc.stepPage(1);
  assert.equal(doc.page, 1);
  doc.stepPage(-1);
  assert.equal(doc.page, 0);
  const layout = doc.layout();
  doc.setViewport({ scrollTop: layout.top(2) + doc.inset - 50, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
  assert.equal(doc.page, 2);
});

test("find searches after typing stops, follows progress and wraps", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.goToPage(1);
  doc.openFind();
  doc.setQuery("tile");
  doc.setQuery("tiles");
  assert.equal(fake.named("find").length, 0);
  await env.flush();
  const [find] = fake.named("find");
  assert.equal(find.params.query, "tiles");
  assert.equal(find.params.startPage, 1);
  const searchId = doc.find.searchId;
  const match = (page: number, index: number) => ({ page, index, snippet: "tiles", rects: [{ x: 10, y: 10, w: 20, h: 8 }] });
  fake.find({ docId: "d1", searchId: 999, matches: [match(0, 0)], scanned: 1, total: 3, done: false });
  assert.equal(doc.find.matches.length, 0, "an old search's results are ignored");
  fake.find({ docId: "d1", searchId: searchId ?? 0, matches: [match(0, 0), match(2, 0)], scanned: 3, total: 3, done: false });
  assert.equal(doc.find.active, 1, "the first match at or after the current page is chosen");
  assert.equal(doc.page, 2);
  fake.find({ docId: "d1", searchId: searchId ?? 0, matches: [match(1, 0)], scanned: 3, total: 3, done: true });
  assert.equal(doc.find.matches.length, 3);
  assert.equal(doc.find.matches[doc.find.active].page, 2, "the chosen match stays chosen as more arrive");
  doc.stepMatch(1);
  assert.equal(doc.find.active, 0);
  doc.stepMatch(-1);
  assert.equal(doc.find.active, 2);
  doc.closeFind();
  assert.equal(doc.find.open, false);
  assert.equal(doc.find.query, "tiles");
  doc.setQuery("[");
  doc.toggleFindOption("regex");
  await env.flush();
  assert.equal(fake.named("find").length, 1, "an invalid pattern isn't sent");
  assert.deepEqual(emptyFind().matches, []);
});

test("dragging with Select selects text, and Highlight marks it in the chosen color", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    selectText: (params) => ({ text: params.granularity === "word" ? "Darkline" : "fast tiles", markdown: "**fast** tiles", rects: [{ x: 10, y: 20, w: 50, h: 10 }] }),
    edit: (params) => ({ changed: [opIn(params).page], dirty: true, canUndo: true, canRedo: false }),
  });
  view(doc);
  await env.flush();
  doc.pointerDown({ page: 0, point: { x: 10, y: 20 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: 60, y: 25 }, clickCount: 1, shift: false, pressed: true });
  await doc.flushSelection();
  assert.equal(doc.isPressing(), true, "the options wait for the button");
  const drawn = doc.version;
  doc.pointerUp({ page: 0, point: { x: 60, y: 25 }, clickCount: 1, shift: false, pressed: false });
  assert.equal(doc.isPressing(), false);
  assert.ok(doc.version > drawn, "letting go draws the options, without waiting for the pointer to move");
  assert.equal(doc.selection?.text, "fast tiles");
  const select = fake.named("selectText")[0].params;
  assert.deepEqual([select.granularity, select.startPage, select.endPage, select.startPt, select.endPt], ["char", 0, 0, [10, 20], [60, 25]]);
  assert.equal(await doc.copySelection(false), true);
  await doc.copySelection(true);
  assert.deepEqual(env.copied, ["fast tiles", "**fast** tiles"]);
  doc.setColor("#5fd068");
  await doc.markSelection("highlight");
  const edit = fake.named("edit").at(-1);
  assert.equal(opOf(edit).type, "highlight");
  assert.equal(opOf(edit).color, "#5fd068");
  assert.equal(doc.selection, null);
  assert.equal(doc.dirty, true);
  assert.equal(doc.canUndo, true);
  doc.pointerDown({ page: 1, point: { x: 5, y: 5 }, clickCount: 2, shift: false, pressed: true });
  await doc.flushSelection();
  const selected = (): { text: string } | null => doc.selection;
  assert.equal(selected()?.text, "Darkline");
});

test("the Highlight tool marks a drag as soon as the drag ends", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    selectText: () => ({ text: "word", rects: [{ x: 1, y: 1, w: 9, h: 9 }] }),
  });
  view(doc);
  await env.flush();
  doc.setTool("highlight");
  doc.pointerDown({ page: 0, point: { x: 1, y: 1 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: 40, y: 5 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: 40, y: 5 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  await doc.flushSelection();
  await settle();
  assert.equal(opOf(fake.named("edit").at(-1)).type, "highlight");
});

test("tools toggle back to Select and Escape unwinds one layer at a time", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("ink");
  assert.equal(doc.tool, "ink");
  doc.setTool("ink");
  assert.equal(doc.tool, "select");
  doc.setTool("note");
  click(doc, 0, 30, 40);
  assert.equal(doc.draft?.kind, "note");
  doc.openFind();
  assert.equal(doc.escape(), true);
  assert.equal(doc.draft, null);
  assert.equal(doc.find.open, true);
  doc.escape();
  assert.equal(doc.find.open, false);
  doc.escape();
  assert.equal(doc.tool, "select");
  assert.equal(doc.escape(), false);
});

test("ink, notes, text and redaction become edits on the right page", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("ink");
  doc.pointerDown({ page: 1, point: { x: 0, y: 0 }, clickCount: 1, shift: false, pressed: true });
  for (let i = 1; i <= 5; i++) doc.pointerMove({ page: 1, point: { x: i * 4, y: i * 2 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 1, point: { x: 24, y: 12 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  const ink = fake.named("edit").at(-1);
  assert.equal(opOf(ink).type, "ink");
  assert.equal(opOf(ink).page, 1);
  assert.ok(((opOf(ink).strokes as number[][][])[0]).length >= 5);
  doc.setTool("note");
  click(doc, 2, 50, 60);
  doc.updateDraft("Check this");
  await doc.commitDraft();
  const note = fake.named("edit").at(-1);
  assert.deepEqual([opOf(note).type, opOf(note).page, opOf(note).contents, opOf(note).at], ["note", 2, "Check this", [50, 50]]);
  doc.setTool("text");
  doc.pointerDown({ page: 0, point: { x: 5, y: 6 }, clickCount: 1, shift: false, pressed: true });
  doc.updateDraft("Approved");
  await doc.commitDraft();
  assert.deepEqual([opOf(fake.named("edit").at(-1)).type, opOf(fake.named("edit").at(-1)).fontSize], ["freetext", 12]);
  doc.setTool("redact");
  doc.pointerDown({ page: 0, point: { x: 10, y: 10 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: 80, y: 40 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: 80, y: 40 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  const redact = fake.named("edit").at(-1);
  assert.equal(opOf(redact).type, "redact");
  assert.deepEqual(opOf(redact).rects, [{ x: 10, y: 10, w: 70, h: 30 }]);
  const before = fake.named("edit").length;
  doc.setTool("note");
  click(doc, 0, 5, 6);
  assert.equal(doc.draft?.kind, "note");
  await doc.commitDraft();
  assert.equal(fake.named("edit").length, before, "an empty note adds nothing");
});

test("undo and redo follow the engine's history", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    undo: () => ({ changed: [0], dirty: false, canUndo: false, canRedo: true }),
    redo: () => ({ changed: [0], dirty: true, canUndo: true, canRedo: false }),
  });
  view(doc);
  await env.flush();
  await doc.undo();
  assert.deepEqual([doc.dirty, doc.canUndo, doc.canRedo], [false, false, true]);
  await doc.redo();
  assert.deepEqual([doc.dirty, doc.canUndo, doc.canRedo], [true, true, false]);
  assert.equal(fake.named("undo")[0].params.docId, "d1");
});

test("page operations rebuild the layout from the engine's new pages", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    edit: (params) => {
      const op = opIn(params);
      if (op.type === "insertBlank") return { pages: [LETTER, LETTER, LETTER, LETTER], dirty: true, canUndo: true };
      if (op.type === "deletePages") return { pages: [LETTER, LETTER], dirty: true, canUndo: true };
      return { changed: op.pages ?? [], dirty: true, canUndo: true };
    },
  });
  view(doc);
  await env.flush();
  await doc.insertBlank(0);
  assert.equal(doc.sizes.length, 4);
  assert.equal(doc.page, 1);
  const blank = opOf(fake.named("edit").at(-1));
  assert.deepEqual([blank.afterPage, blank.width, blank.height], [0, 612, 792]);
  await doc.deletePages([3]);
  assert.equal(doc.sizes.length, 2);
  await doc.deletePages([0, 1]);
  assert.equal(doc.problem?.title, "Couldn't delete pages");
  await doc.rotatePages([0], 90);
  assert.equal(opOf(fake.named("edit").at(-1)).delta, 90);
  await doc.movePage(0, 1);
  assert.deepEqual(opOf(fake.named("edit").at(-1)), { type: "reorderPages", order: [1, 0] });
});

test("a blank page goes before the first page, between any two and after the last", async () => {
  let count = 3;
  const { fake, env, doc } = await opened("file:///x/a.pdf", { edit: () => ({ pages: Array.from({ length: ++count }, () => LETTER), dirty: true, canUndo: true }) });
  view(doc);
  await env.flush();
  const layout = doc.layout();
  const gaps = pageGaps(layout, 0, 3);
  assert.deepEqual(gaps.map((gap) => gap.at), [0, 1, 2, 3]);
  gaps.slice(1, 3).forEach((gap) => {
    const above = pageRect(layout, gap.at - 1);
    const middle = (above.y + above.h + pageRect(layout, gap.at).y) / 2;
    assert.ok(Math.abs(gap.zone.y + gap.zone.h / 2 - middle) <= 1, `${gap.at} is off the middle of its gap`);
  });
  for (const at of [0, 2, 5]) {
    await doc.insertBlank(at - 1);
    assert.equal(opOf(fake.named("edit").at(-1)).afterPage, at - 1);
    assert.equal(doc.page, at);
  }
  assert.equal(await doc.run("pdf-viewer.insertBlank"), true);
  assert.equal(opOf(fake.named("edit").at(-1)).afterPage, 5);
});

test("a gap shows its button once the pointer rests there, and only while pages can be added", async () => {
  const { env, doc } = await opened("file:///x/a.pdf");
  view(doc);
  await env.flush();
  doc.hoverGap("page-gap-1", true);
  doc.hoverGap("page-gap-1", false);
  await env.flush();
  assert.equal(doc.gap, null, "passing over it shows nothing");
  doc.hoverGap("page-gap-1", true);
  assert.equal(doc.gap, null);
  await env.flush();
  assert.equal(doc.gap, "page-gap-1");
  doc.hoverGap("page-gap-2", false);
  assert.equal(doc.gap, "page-gap-1");
  doc.hoverGap("page-gap-1", false);
  assert.equal(doc.gap, null);
  assert.equal(doc.takesPages(), true);
  doc.setTool("highlight");
  assert.equal(doc.takesPages(), false);
});

test("the first save of a new PDF asks where, and the tab moves to that file", async () => {
  const prepared: string[] = [];
  const moved: string[][] = [];
  const url = "file:///storage/documents/new-1/Untitled.pdf";
  const { fake, env, registry, doc } = await opened(url, {}, {
    blank: { owns: (path) => path.startsWith("/storage/documents/new-"), prepare: async (path) => void prepared.push(path) },
    moveTab: async (tabId, to) => void moved.push([tabId, to]),
  });
  assert.deepEqual([doc.status, doc.name, doc.localPath()], ["ready", "Untitled.pdf", null]);
  assert.deepEqual(prepared, ["/storage/documents/new-1/Untitled.pdf"]);
  assert.equal(await doc.save(false), false, "leaving the save panel saves nothing");
  assert.equal(fake.named("save").length, 0);
  env.savePaths.push("/Users/me/My plan.pdf");
  assert.equal(await doc.save(false), true);
  assert.equal(fake.named("save").at(-1)?.params.path, "/Users/me/My plan.pdf");
  assert.deepEqual(moved, [["tab-1", "file:///Users/me/My%20plan.pdf"]]);
  assert.equal(doc.name, "My plan.pdf");
  const opens = fake.named("open").length;
  assert.equal(registry.open("tab-1", moved[0][1]), doc);
  await settle();
  assert.equal(fake.named("open").length, opens, "the document stays open while its tab moves");
  assert.equal(await doc.save(false), true);
  assert.equal(moved.length, 1);
});

test("forms toggle checkboxes and edit text fields in place", async () => {
  const { fake, env, doc } = await opened("file:///x/form.pdf", {
    open: () => ({ docId: "f1", pages: [LETTER], forms: true }),
    forms: () => ({ fields: [
      { id: "agree", page: 0, rect: { x: 10, y: 10, w: 12, h: 12 }, kind: "checkbox", name: "Agree", value: "" },
      { id: "name", page: 0, rect: { x: 10, y: 40, w: 200, h: 20 }, kind: "text", name: "Name", value: "" },
    ] }),
  });
  view(doc);
  await env.flush();
  assert.equal(doc.fields.length, 2);
  doc.pointerDown({ page: 0, point: { x: 15, y: 15 }, clickCount: 1, shift: false, pressed: true });
  await settle();
  assert.deepEqual(fake.named("edit").at(-1)?.params, { docId: "f1", op: { type: "setField", name: "Agree", value: "On" } });
  doc.pointerDown({ page: 0, point: { x: 50, y: 50 }, clickCount: 1, shift: false, pressed: true });
  assert.equal(doc.fieldEdit?.fieldId, "name");
  doc.updateFieldEdit("Ada Lovelace");
  await doc.commitFieldEdit();
  assert.deepEqual(opOf(fake.named("edit").at(-1)), { type: "setField", name: "Name", value: "Ada Lovelace" });
});

test("links jump inside the PDF or open in a new tab", async () => {
  const { env, doc } = await opened("file:///x/a.pdf", {
    links: (params) => (params.page === 0 ? { links: [{ rect: { x: 0, y: 0, w: 50, h: 10 }, page: 2 }, { rect: { x: 0, y: 20, w: 50, h: 10 }, url: "https://ardia.dev" }] } : { links: [] }),
  });
  view(doc);
  await env.flush();
  doc.pointerDown({ page: 0, point: { x: 5, y: 5 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: 5, y: 5 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  assert.equal(doc.page, 2);
  doc.pointerDown({ page: 0, point: { x: 5, y: 25 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: 5, y: 25 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  assert.deepEqual(env.opened, ["https://ardia.dev"]);
  for (const url of ["javascript:alert(1)", "file:///etc/passwd", "ardia://settings", "chrome://version"]) {
    await doc.followLink({ page: null, top: null, url });
    assert.equal(doc.notice?.text, "This link can't be opened here", url);
  }
  assert.deepEqual(env.opened, ["https://ardia.dev"], "only web links open");
});

test("saving writes over a local file, asks where for a web PDF, and offers a retry", async () => {
  const local = await opened();
  await local.doc.edit("highlight", { page: 0, rects: [] }, [0]);
  assert.equal(await local.doc.save(false), true);
  assert.equal(local.fake.named("save")[0].params.path, "/Users/me/paper.pdf");
  assert.equal(local.doc.dirty, false);
  assert.equal(local.doc.notice?.text, "Saved");
  let fail = true;
  const web = await opened("https://a.test/w.pdf", {
    save: () => {
      if (fail) throw new RpcError(-32603, "Disk full");
      return { path: "/out/w.pdf" };
    },
  });
  assert.equal(await web.doc.save(false), false, "nothing is saved when the panel is cancelled");
  assert.equal(web.fake.named("save").length, 0);
  web.env.savePaths.push("/out/w.pdf");
  assert.equal(await web.doc.save(false), false);
  assert.equal(web.doc.problem?.title, "Couldn't save PDF");
  assert.equal(web.doc.problem?.retry, true);
  fail = false;
  await web.doc.retry();
  assert.equal(web.doc.problem, null);
  assert.equal(web.doc.savePath, "/out/w.pdf");
  assert.equal(web.fake.named("save").at(-1)?.params.path, "/out/w.pdf");
});

test("printing an edited PDF prints a fresh copy", async () => {
  const { fake, env, doc } = await opened();
  await doc.print();
  assert.deepEqual(env.printed, ["/Users/me/paper.pdf"]);
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  await doc.print();
  assert.match(env.printed[1], /^\/storage\/documents\/print-/);
  assert.equal(fake.named("save").at(-1)?.params.copy, true);
});

test("read mode loads the reflowed text once and remembers its look", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    flow: () => ({ blocks: [{ kind: "heading", text: "Intro", level: 1, page: 0 }, { kind: "paragraph", text: "Body", page: 0 }] }),
  });
  doc.toggleReadMode();
  await settle();
  assert.equal(doc.mode, "read");
  assert.equal(doc.flow?.length, 2);
  await doc.setMode("page");
  await doc.setMode("read");
  assert.equal(fake.named("flow").length, 1);
  doc.setReadPaper("sepia");
  doc.stepReadSize(1);
  assert.equal(doc.readSize, 19);
  doc.stepReadSize(-1);
  doc.stepReadSize(-1);
  assert.equal(doc.readSize, 16);
  assert.equal((env.prefs.get("prefs") as { readPaper: string }).readPaper, "sepia");
});

test("commands route to the document", async () => {
  const { registry, doc } = await opened();
  view(doc);
  assert.equal(await registry.run("tab-1", "pdf-viewer.toggleSidebar"), true);
  assert.equal(doc.sidebarOpen, true);
  await registry.run("tab-1", "pdf-viewer.find");
  assert.equal(doc.find.open, true);
  await registry.run("tab-1", "pdf-viewer.fitPage");
  assert.equal(doc.zoomMode, "fitPage");
  assert.equal(await registry.run("tab-1", "pdf-viewer.unknown"), false);
  assert.equal(await registry.run("missing", "pdf-viewer.find"), false);
  assert.equal(await registry.run(null, "pdf-viewer.find"), false);
});

test("the registry reuses a tab's document, reloads a new address and closes cleanly", async () => {
  const { fake, env, registry, doc } = await opened();
  assert.equal(registry.open("tab-1", "file:///Users/me/paper.pdf#page=2"), doc);
  assert.equal(fake.named("open").length, 1);
  let version = 0;
  const stale = doc.bind("view:1", (next) => (version = -next));
  const unbind = doc.bind("view:1", (next) => (version = next));
  assert.equal(doc.viewCount(), 1, "a remounted view replaces its listener");
  doc.toggleSidebar();
  await env.flush();
  assert.ok(version > 0, "only the live listener hears changes");
  stale();
  assert.equal(doc.viewCount(), 1, "an old unbind leaves the newer listener alone");
  unbind();
  assert.equal(doc.viewCount(), 0);
  registry.open("tab-1", "file:///Users/me/other.pdf");
  await settle();
  assert.equal(fake.named("open").length, 2);
  assert.deepEqual(fake.named("close")[0].params, { docId: "d1" });
  await registry.close("tab-1");
  assert.equal(registry.get("tab-1"), null);
  assert.equal(fake.named("close").length, 2);
  assert.equal(registry.routed("d1"), null);
});

test("after the engine restarts, open documents reopen and lost edits are reported", async () => {
  let opens = 0;
  const { fake, env, registry, doc } = await opened("file:///x/a.pdf", {
    open: () => ({ docId: `d${++opens}`, pages: [LETTER, LETTER] }),
  });
  view(doc);
  await env.flush();
  doc.goToPage(1);
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  fake.restart();
  await settle();
  await env.flush();
  assert.equal(doc.docId, "d2");
  assert.equal(registry.routed("d2"), doc);
  assert.equal(doc.problem?.title, "The PDF engine restarted");
  assert.equal(doc.page, 1);
});

test("preferences and signatures load, merge and persist", async () => {
  const fake = fakeEngine();
  const env = fakeServices(fake.engine);
  env.prefs.set("prefs", { paper: "dark", perRow: 2, zoomMode: "nonsense", readSize: 999, color: "#123456" });
  env.prefs.set("signatures", [{ id: "s1", name: "Me", strokes: [[[0, 0], [1, 1]]], width: 10, height: 5 }, { bogus: true }]);
  const registry = new Registry(env.services);
  await registry.loadPrefs();
  assert.equal(registry.prefs.paper, "dark");
  assert.equal(registry.prefs.perRow, 2);
  assert.equal(registry.prefs.zoomMode, "auto");
  assert.equal(registry.prefs.readSize, DEFAULT_PREFS.readSize);
  assert.equal(registry.prefs.color, "#123456");
  assert.equal(registry.signatures.length, 1);
  const doc = registry.open("t", "file:///a.pdf");
  assert.equal(doc.paper, "dark");
  const signature = buildSignature("s2", [[[10, 20], [30, 25]], [[5, 5]]], null);
  assert.ok(signature);
  await registry.saveSignature(signature);
  assert.equal((env.prefs.get("signatures") as unknown[]).length, 2);
  await registry.removeSignature("s1");
  assert.deepEqual(registry.signatures.map((entry) => entry.id), ["s2"]);
  assert.deepEqual(mergePrefs(null), DEFAULT_PREFS);
  assert.deepEqual(mergeSignatures("x"), []);
});

test("signatures are trimmed to their ink and typed names stand alone", () => {
  const drawn = buildSignature("a", [[[10, 20], [30, 40]], [[50, 25], [60, 30]]], null);
  assert.deepEqual(drawn && [drawn.width, drawn.height], [54, 24]);
  assert.deepEqual(drawn?.strokes[0][0], [2, 2]);
  const typed = buildSignature("b", [], "  Ada  ");
  assert.equal(typed?.text, "Ada");
  assert.equal(buildSignature("c", [[[1, 1]]], ""), null);
});

test("placing a signature puts it where the page was clicked and can save it", async () => {
  const { fake, env, registry, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("signature");
  doc.pointerDown({ page: 1, point: { x: 100, y: 500 }, clickCount: 1, shift: false, pressed: true });
  assert.deepEqual(doc.signatureSheet, { page: 1, at: { x: 100, y: 500 } });
  const signature = buildSignature("s", [[[0, 0], [100, 40]]], null);
  assert.ok(signature);
  await doc.placeSignature(signature, true);
  const edit = fake.named("edit").at(-1);
  assert.equal(opOf(edit).type, "signature");
  const rect = opOf(edit).rect as { x: number; y: number; w: number; h: number };
  assert.equal(rect.x, 100);
  const points = (opOf(edit).strokes as number[][][]).flat();
  assert.ok(points.every(([x, y]) => x >= 0 && x <= rect.w + 0.001 && y >= 0 && y <= rect.h + 0.001));
  assert.ok(points.some(([x]) => x > 1), "strokes are in points inside the rectangle");
  assert.equal(registry.signatures.length, 1);
  assert.equal(doc.tool, "select");
});

test("one registry is shared by the main script and every view", () => {
  const holder = globalThis as unknown as { __darklinePdf?: Registry };
  delete holder.__darklinePdf;
  let made = 0;
  const create = () => {
    made++;
    return new Registry(fakeServices(fakeEngine().engine).services);
  };
  const first = sharedRegistry(create);
  assert.equal(sharedRegistry(create), first);
  assert.equal(made, 1);
  delete holder.__darklinePdf;
});

test("a navigation that finishes closing after a newer one never overwrites it", async () => {
  let release: () => void = () => {};
  let slow = false;
  let opens = 0;
  const { fake, registry, doc } = await opened("file:///x/a.pdf", {
    open: (params) => ({ docId: `d${++opens}`, pages: [LETTER], title: String(params.path) }),
    close: () => (slow ? new Promise<void>((done) => (release = done)) : null),
  });
  slow = true;
  registry.open("tab-1", "file:///x/b.pdf");
  await settle();
  slow = false;
  registry.open("tab-1", "file:///x/c.pdf");
  await settle();
  assert.equal(doc.url, "file:///x/c.pdf");
  assert.equal(doc.status, "ready");
  release();
  await settle();
  assert.equal(doc.url, "file:///x/c.pdf", "the older navigation leaves the newer one alone");
  assert.equal(doc.name, "c.pdf");
  assert.equal(doc.status, "ready");
  assert.equal(doc.docId, "d2");
  assert.deepEqual(fake.named("open").map((call) => call.params.path), ["/x/a.pdf", "/x/c.pdf"]);
});

test("addresses that differ only by query are different documents with their own staging files", async () => {
  const { env, registry, doc } = await opened("https://openreview.net/pdf?id=A");
  const first = env.fetched[0].path;
  assert.equal(registry.open("tab-1", "https://openreview.net/pdf?id=A#page=2"), doc);
  assert.equal(env.fetched.length, 1, "a page fragment keeps the same document");
  registry.open("tab-1", "https://openreview.net/pdf?id=B");
  await settle();
  assert.equal(env.fetched.length, 2, "another id loads another document");
  assert.notEqual(env.fetched[1].path, first);
  assert.equal(doc.url, "https://openreview.net/pdf?id=B");
  assert.ok(env.fetched[1].path.startsWith(`/storage/documents/${hashText("https://openreview.net/pdf?id=B")}-`));
});

test("Save a copy… of a local PDF keeps its edits, history and file", async () => {
  const { fake, env, doc } = await opened("file:///Users/me/paper.pdf", {
    save: (params) => ({ path: params.path, copy: params.copy === true, dirty: params.copy === true, canUndo: params.copy === true, canRedo: false }),
  });
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  env.savePaths.push("/Users/me/Desktop/copy.pdf");
  assert.equal(await doc.save(true), true);
  assert.deepEqual(fake.named("save")[0].params, { docId: "d1", path: "/Users/me/Desktop/copy.pdf", copy: true });
  assert.deepEqual([doc.dirty, doc.canUndo, doc.localPath(), doc.savePath], [true, true, "/Users/me/paper.pdf", null]);
  assert.equal(doc.notice?.text, "Saved copy to copy.pdf");
  env.savePaths.push("/Users/me/paper.pdf");
  assert.equal(await doc.save(true), true);
  assert.equal(fake.named("save")[1].params.copy, undefined, "choosing the same file saves it in place");
  assert.equal(doc.dirty, false);
});

test("the first save of a web PDF adopts the saved file", async () => {
  const { fake, env, doc } = await opened("https://a.test/w.pdf", { save: () => ({ canUndo: false, canRedo: false }) });
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  env.savePaths.push("/out/w.pdf");
  assert.equal(await doc.save(true), true);
  assert.equal(fake.named("save")[0].params.copy, undefined);
  assert.deepEqual([doc.dirty, doc.canUndo, doc.localPath(), doc.path], [false, false, "/out/w.pdf", "/out/w.pdf"]);
  assert.equal(doc.notice?.text, "Saved");
});

test("a download that answers with an error status fails and leaves no file behind", async () => {
  for (const status of [404, 403, 500]) {
    const { fake, env, doc } = await opened("https://a.test/gone.pdf", {}, {
      download: async () => {
        throw new HttpStatusError(status);
      },
    });
    assert.equal(doc.status, "error");
    assert.match(doc.problem?.message ?? "", new RegExp(String(status)));
    assert.equal(fake.named("open").length, 0, "stale bytes are never opened");
    assert.equal(env.removed.length, 1);
    assert.match(env.removed[0], /^\/storage\/documents\//);
  }
});

test("staging and print copies are removed when they are no longer needed", async () => {
  const { env, registry, doc } = await opened("https://a.test/one.pdf");
  const staged = env.fetched[0].path;
  assert.deepEqual(env.removed, []);
  await doc.edit("highlight", { page: 0, rects: [] }, [0]);
  await doc.print();
  assert.match(env.printed[0], /^\/storage\/documents\/print-/);
  assert.deepEqual(env.removed, [env.printed[0]], "the print copy goes once printing finishes");
  registry.open("tab-1", "https://a.test/two.pdf");
  await settle();
  assert.deepEqual(env.removed.slice(1), [staged], "loading another address removes the old staging file");
  const second = env.fetched[1].path;
  await registry.close("tab-1");
  assert.deepEqual(env.removed.slice(2), [second], "closing removes the staging file");
  const local = await opened("file:///Users/me/paper.pdf");
  await local.registry.close("tab-1");
  assert.deepEqual(local.env.removed, [], "a local PDF is never removed");
});

test("a 10,000 page PDF scrolls through a window that stays under the shell's length limit", async () => {
  const many = Array.from({ length: 10000 }, () => LETTER);
  const { env, doc } = await opened("file:///x/huge.pdf", { open: () => ({ docId: "big", pages: many }) });
  doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
  await env.flush();
  const layout = doc.layout();
  assert.ok(layout.height + TOP_INSET > MAX_SPAN * 10);
  for (const page of [0, 1, 119, 120, 121, 4999, 9998, 9999]) {
    doc.goToPage(page);
    const physical = doc.target.top - doc.scrollBase;
    assert.ok(physical >= 0 && physical <= MAX_SPAN - 700, `page ${page + 1} scrolls to ${physical}`);
    doc.setViewport({ scrollTop: physical, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
    const top = pageRect(layout, page).y + doc.inset - doc.scrollBase;
    assert.ok(top >= 0 && top + pageRect(layout, page).h <= MAX_SPAN, `page ${page + 1} sits inside the window at ${top}`);
    assert.ok(top < physical + 700 && top + pageRect(layout, page).h > physical, `page ${page + 1} is on screen`);
    if (page < 9999) assert.equal(doc.page, page, `page ${page + 1} is the current page`);
  }
  doc.goToPage(0);
  let physical = doc.target.top - doc.scrollBase;
  let logical = doc.target.top;
  for (let step = 0; step < 400; step++) {
    physical += 600;
    logical += 600;
    const nonce = doc.target.nonce;
    doc.setViewport({ scrollTop: physical, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
    assert.equal(doc.scroll.y + doc.inset, logical, "scrolling moves the document exactly as far as the wheel");
    if (doc.target.nonce !== nonce) physical = doc.target.top - doc.scrollBase;
    assert.ok(physical >= 0 && physical <= MAX_SPAN - 700);
  }
  assert.ok(doc.scrollBase > 0, "the window moved with the reader");
});

test("a normal PDF keeps its 1:1 scroll coordinates", async () => {
  const { doc } = await opened();
  view(doc);
  doc.goToPage(2);
  assert.equal(doc.scrollBase, 0);
  view(doc, 1500);
  assert.equal(doc.scroll.y, 1500 - TOP_INSET);
  assert.equal(doc.scrollBase, 0);
});

test("pending overlays bridge highlight and ink edits until fresh tiles land", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  const initialJobs = fake.named("renderTiles")[0].params.jobs as Array<{ key: string; page: number; scaleQ: number; col: number; row: number; preview: boolean }>;
  const p0Jobs = initialJobs.filter((j) => j.page === 0);
  for (const job of p0Jobs) {
    fake.tile({ docId: "d1", key: job.key, page: job.page, scaleQ: job.scaleQ, col: job.col, row: job.row, preview: job.preview, theme: "paper", path: `/cache/${job.key}.png`, solid: null, x: 0, y: 0, w: 100, h: 100, pw: 100, ph: 100 });
  }
  doc.selection = { page: 0, rects: [{ x: 10, y: 20, w: 80, h: 14 }], text: "Hello", markdown: "Hello", anchor: { x: 10, y: 20 }, focus: { x: 90, y: 34 } };
  await doc.markSelection("highlight");
  assert.equal(doc.pendingOverlays.length, 1);
  assert.equal(doc.pendingOverlays[0].kind, "highlight");
  assert.ok(doc.previewFor(0)?.path, "prior preview stays visible while new revision renders");
  land(fake, doc, 0);
  assert.equal(doc.pendingOverlays.length, 1, "the overlay stays while the fresh tiles decode");
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0, "pending overlay clears once fresh revision tiles arrive");
});

test("an edited page swaps old pixels, new pixels and overlay in one step", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  land(fake, doc, 0);
  await env.flush();
  const before = doc.rev(0);
  const old = doc.sharpTilesFor(0).map((tile) => tile.key);
  assert.ok(old.length > 0);
  draw(doc, 10);
  assert.equal(doc.pendingOverlays.length, 1, "the stroke is an overlay in the same frame the pen lifts");
  await settle();
  assert.equal(doc.rev(0), before + 1);
  assert.deepEqual(doc.sharpTilesFor(0).map((tile) => tile.key), old, "the page keeps its pixels while it renders");
  land(fake, doc, 0);
  const during = doc.sharpTilesFor(0).map((tile) => tile.key);
  assert.deepEqual(during.slice(-old.length), old, "old tiles stay on top so an undecoded tile is never seen");
  assert.ok(during.length > old.length, "new tiles are mounted underneath to decode");
  const previews = doc.previewsFor(0).map((tile) => tile.key.split(":")[0]);
  assert.deepEqual(previews, [`0.${before + 1}`, `0.${before}`]);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0);
  assert.ok(doc.sharpTilesFor(0).every((tile) => tile.key.startsWith(`0.${before + 1}:`)));
  assert.equal(doc.previewsFor(0).length, 1);
});

test("a second stroke drawn before the first lands keeps its own overlay", async () => {
  const waiting: Array<() => void> = [];
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    edit: () => new Promise((done) => waiting.push(() => done({ changed: [0], dirty: true, canUndo: true, canRedo: false }))),
  });
  view(doc);
  await env.flush();
  land(fake, doc, 0);
  await env.flush();
  draw(doc, 10);
  draw(doc, 60);
  assert.equal(doc.pendingOverlays.length, 2);
  await settle();
  assert.equal(waiting.length, 1, "edits reach the engine one at a time, in order");
  waiting[0]();
  await settle();
  land(fake, doc, 0);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 1, "only the stroke in the new pixels is dropped");
  assert.equal((doc.pendingOverlays[0] as { points: number[][] }).points[0][1], 60);
  waiting[1]();
  await settle();
  land(fake, doc, 0);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0);
});

test("a new edit during the swap keeps the pixels that are on screen", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  land(fake, doc, 0);
  await env.flush();
  const old = doc.sharpTilesFor(0).map((tile) => tile.key);
  draw(doc, 10);
  await settle();
  land(fake, doc, 0);
  draw(doc, 60);
  await settle();
  assert.deepEqual(doc.sharpTilesFor(0).map((tile) => tile.key), old, "the half-shown revision is skipped, not flashed");
  await env.flush();
  assert.deepEqual(doc.sharpTilesFor(0).map((tile) => tile.key), old, "the cancelled swap never runs");
  assert.equal(doc.pendingOverlays.length, 2);
  land(fake, doc, 0);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0);
});

test("a failed edit takes its overlay back and keeps the page", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    edit: () => {
      throw new Error("no");
    },
  });
  view(doc);
  await env.flush();
  land(fake, doc, 0);
  await env.flush();
  const old = doc.sharpTilesFor(0).map((tile) => tile.key);
  draw(doc, 10);
  assert.equal(doc.pendingOverlays.length, 1);
  await settle();
  assert.equal(doc.pendingOverlays.length, 0);
  assert.deepEqual(doc.sharpTilesFor(0).map((tile) => tile.key), old);
});

test("a dropped signature stays covered at its old place until the page is redrawn", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    edit: (params) => ({ changed: [0], dirty: true, canUndo: true, canRedo: false, annotId: opIn(params).type === "signature" ? "0:0" : (opIn(params).id ?? null) }),
  });
  view(doc);
  await env.flush();
  land(fake, doc, 0);
  doc.openSignatureTool();
  await doc.placeSignature(buildSignature("sig-1", [[[0, 0], [40, 10], [80, 0]]], null)!, false);
  land(fake, doc, 0);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0);
  const placed = { ...doc.selectedAnnot!.rect };
  const corner = { x: placed.x + placed.w, y: placed.y + placed.h };
  doc.pointerDown({ page: 0, point: corner, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: corner.x + 40, y: corner.y + 20 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: corner.x + 40, y: corner.y + 20 }, clickCount: 1, shift: false, pressed: false });
  const overlay = doc.pendingOverlays[0] as { cover: { rect: unknown }; rect: { w: number } };
  assert.deepEqual(overlay.cover.rect, placed, "the old signature is hidden without a gap after the drag ends");
  assert.ok(overlay.rect.w > placed.w);
  await settle();
  land(fake, doc, 0);
  await env.flush();
  assert.equal(doc.pendingOverlays.length, 0);
});

test("Read opens at the current page and follows page jumps", async () => {
  const { doc } = await opened("file:///x/a.pdf", { flow: () => ({ blocks: [0, 1, 2].map((page) => ({ kind: "paragraph", page, text: `p${page}` })) }) });
  view(doc);
  doc.goToPage(2);
  await doc.setMode("read");
  assert.equal(doc.readRun.first, 2);
  const { nonce } = doc.readTarget;
  assert.equal(doc.readTarget.top, doc.readRun.y - 12);
  assert.deepEqual(doc.readMeasures(), [1], "the page above is measured before it's put in");
  doc.noteReadHeight(1, 500, 799, doc.readSize);
  assert.equal(doc.readRun.first, 2, "a height from another width is ignored");
  const { y } = doc.readRun;
  doc.noteReadHeight(1, 500, 800, doc.readSize);
  assert.deepEqual([doc.readRun.first, doc.readRun.y], [1, y - 500], "it goes in above without moving the reader");
  assert.equal(doc.readTarget.nonce, nonce);
  doc.goToPage(0);
  assert.deepEqual([doc.page, doc.readRun.first, doc.readTarget.top], [0, 0, 0]);
  assert.ok(doc.readTarget.nonce > nonce);
});

test("clicking inside or outside an open note popover never spawns a duplicate note", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("note");
  click(doc, 0, 60, 80);
  assert.ok(doc.draft);
  const firstAt = doc.draft.at;
  const [card] = doc.notes().cards;
  const inside = toPage(doc.layout(), { x: card.x + 40, y: card.y + 20 }).point;
  click(doc, 0, inside.x, inside.y);
  assert.deepEqual(doc.draft?.at, firstAt, "click inside popover box is ignored by canvas");
  click(doc, 0, 200, 600);
  assert.equal(doc.draft, null, "click outside popover dismisses instead of placing another note");
  click(doc, 0, 60, 80);
  assert.ok(doc.draft);
  doc.setTool("ink");
  assert.equal(doc.draft, null, "switching tools dismisses open draft");
});

test("draw customization persists ink color, width and opacity and passes them to edits", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setInkColor("#e5484d");
  doc.setInkWidth(5.5);
  doc.setInkOpacity(0.42);
  doc.setTool("ink");
  doc.pointerDown({ page: 0, point: { x: 10, y: 10 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: 40, y: 20 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: 60, y: 30 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  const edit = fake.named("edit").at(-1);
  assert.equal(opOf(edit).type, "ink");
  assert.equal(opOf(edit).color, "#e5484d");
  assert.equal(opOf(edit).width, 5.5);
  assert.equal(opOf(edit).opacity, 0.42);
});

test("sign tool opens immediately and placed signatures can be dragged, resized and deleted", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    edit: (params) => {
      const op = params.op as Record<string, unknown>;
      return { changed: [Number(op.page ?? 0)], dirty: true, canUndo: true, canRedo: false, annotId: op.type === "signature" ? "0:0" : (op.id ?? null) };
    },
  });
  view(doc);
  await env.flush();
  doc.openSignatureTool();
  assert.equal(doc.tool, "signature");
  assert.ok(doc.signatureSheet, "clicking sign opens signature drawer right away");
  const sig = buildSignature("sig-1", [[[0, 0], [40, 10], [80, 0]]], null)!;
  await doc.placeSignature(sig, false);
  assert.equal(doc.tool, "select");
  assert.equal(doc.selectedAnnot?.id, "0:0");
  const placed = { ...doc.selectedAnnot!.rect };
  doc.pointerDown({ page: 0, point: { x: placed.x + 20, y: placed.y + 10 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: placed.x + 70, y: placed.y + 50 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: placed.x + 70, y: placed.y + 50 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  const moveOp = opOf(fake.named("edit").at(-1));
  assert.equal(moveOp.type, "moveAnnot");
  assert.ok((moveOp.rect as { x: number }).x > placed.x + 40);
  const moved = { ...doc.selectedAnnot!.rect };
  doc.pointerDown({ page: 0, point: { x: moved.x + moved.w, y: moved.y + moved.h }, clickCount: 1, shift: false, pressed: true });
  doc.pointerMove({ page: 0, point: { x: moved.x + moved.w + 40, y: moved.y + moved.h + 20 }, clickCount: 1, shift: false, pressed: true });
  doc.pointerUp({ page: 0, point: { x: moved.x + moved.w + 40, y: moved.y + moved.h + 20 }, clickCount: 1, shift: false, pressed: false });
  await settle();
  const resizeOp = opOf(fake.named("edit").at(-1));
  assert.equal(resizeOp.type, "moveAnnot");
  assert.ok((resizeOp.rect as { w: number }).w > moved.w + 30);
  await doc.deleteSelectedAnnot();
  assert.equal(doc.selectedAnnot, null);
  assert.equal(opOf(fake.named("edit").at(-1)).type, "deleteAnnot");
});

test("match theme paper tracks host dark and light changes", async () => {
  const { fake, env, registry, doc } = await opened();
  view(doc);
  await env.flush();
  assert.equal(doc.paper, "theme");
  assert.equal(fake.named("renderTiles").at(-1)?.params.theme, "paper");
  registry.setThemeDark(true);
  await env.flush();
  assert.equal(fake.named("renderTiles").at(-1)?.params.theme, "dark");
  registry.setThemeDark(false);
  await env.flush();
  assert.equal(fake.named("renderTiles").at(-1)?.params.theme, "paper");
});

const touch = (page: number, x: number, y: number, extra: Partial<{ clickCount: number; pressed: boolean }> = {}) => ({ page, point: { x, y }, clickCount: 1, shift: false, pressed: true, ...extra });

function click(doc: DocumentStore, page: number, x: number, y: number): void {
  doc.pointerDown(touch(page, x, y));
  doc.pointerUp(touch(page, x, y, { pressed: false }));
}

function sharpJobs(fake: ReturnType<typeof fakeEngine>): number {
  return fake.named("renderTiles").flatMap((call) => call.params.jobs as TileJobLike[]).filter((job) => !job.preview).length;
}

test("a pinch scales what is on screen, stays under the fingers and draws new tiles only when it ends", async () => {
  const { fake, env, doc } = await opened();
  view(doc, 300);
  await env.flush();
  land(fake, doc, 0);
  await env.flush();
  const at = { x: 260, y: 340 };
  const under = () => toPage(doc.layout(), { x: doc.scroll.x + at.x, y: doc.scroll.y + at.y });
  const start = under();
  const zoom = doc.layout().zoom;
  const asked = sharpJobs(fake);
  const renders: number[] = [];
  doc.bind("count", (version) => renders.push(version));
  doc.pinch(0, at, "started");
  for (let step = 0; step < 60; step++) {
    for (let burst = 0; burst < 4; burst++) doc.pinch(0.002, at, "moved");
    const [frame] = [...env.queue.entries()].slice(-2);
    assert.ok(frame);
    for (const [id, run] of [...env.queue]) {
      if (run.toString().includes("followZoom") || run.toString().includes("listener(")) {
        env.queue.delete(id);
        run();
      }
    }
    const now = under();
    assert.equal(now.page, start.page);
    assert.ok(Math.abs(now.point.y - start.point.y) < 1.5, `step ${step}: ${now.point.y} left ${start.point.y}`);
    assert.ok(doc.sharpTilesFor(0).length > 0, "the page is never blank");
  }
  assert.ok(Math.abs(doc.layout().zoom / zoom - Math.exp(0.48)) < 0.001, "no small step is lost");
  assert.ok(renders.length <= 130, `${renders.length} renders for 240 events`);
  assert.equal(sharpJobs(fake), asked, "nothing sharp is drawn during the gesture");
  doc.pinch(0, at, "ended");
  assert.equal(doc.isZooming(), false);
  await env.flush();
  assert.ok(sharpJobs(fake) > asked, "the settled zoom is drawn sharp");
  const settled = under();
  assert.ok(Math.abs(settled.point.y - start.point.y) < 2 && Math.abs(settled.point.x - start.point.x) < 2);
});

test("a pinch without an end settles by itself and a grid keeps its shape until then", async () => {
  const sizes = Array.from({ length: 12 }, () => LETTER);
  const { env, doc } = await opened("file:///x/a.pdf", { open: () => ({ docId: "d1", pages: sizes }) });
  view(doc);
  await env.flush();
  doc.setPerRow(4);
  await env.flush();
  const small = doc.layout().zoom;
  for (let step = 0; step < 20; step++) {
    doc.pinch(0.1, { x: 300, y: 300 });
    assert.equal(doc.layout().arrange.perRow, 4, "rows never jump under the fingers");
  }
  assert.equal(doc.isZooming(), true);
  await env.flush();
  assert.equal(doc.isZooming(), false);
  assert.ok(doc.layout().zoom > small * 4);
  assert.equal(doc.layout().arrange.perRow, 1);
});

const MARKED = {
  annots: [
    { page: 0, index: 0, kind: "highlight", rect: [100, 100, 200, 14], lines: [[100, 100, 200, 14]], color: "#ffd400", contents: "" },
    { page: 0, index: 1, kind: "ink", rect: [100, 200, 80, 40], color: "#2563eb", contents: "" },
    { page: 0, index: 2, kind: "square", rect: [100, 300, 80, 40], color: "#e5484d", contents: "" },
    { page: 0, index: 3, kind: "text", rect: [400, 100, 20, 20], color: "#ffd400", contents: "remember" },
    { page: 0, index: 4, kind: "freetext", rect: [300, 300, 90, 20], color: "#1c1c24", contents: "typed" },
    { page: 0, index: 5, kind: "underline", rect: [100, 500, 200, 14], lines: [[100, 500, 200, 14]], color: "#e5484d", contents: "see p. 4" },
  ],
};

async function marked(handlers: Record<string, Handler> = {}) {
  const made = await opened("file:///x/a.pdf", { annots: () => MARKED, ...handlers });
  view(made.doc);
  await made.env.flush();
  return made;
}

test("clicking any mark selects it, and its color, note and delete act on that mark", async () => {
  const { fake, env, doc } = await marked();
  const last = () => opOf(fake.named("edit").at(-1));
  for (const [x, y, kind] of [[150, 107, "highlight"], [130, 220, "ink"], [102, 320, "square"], [320, 310, "freetext"], [150, 507, "underline"]] as const) {
    click(doc, 0, x, y);
    assert.equal(doc.selectedAnnot?.kind, kind);
    assert.equal(doc.selectedAnnot?.mode, "idle");
    assert.equal(doc.selection, null);
  }
  click(doc, 0, 150, 107);
  await doc.recolorSelected(HIGHLIGHT_COLORS[2]);
  assert.deepEqual([last().type, last().index, last().color, last().contents], ["note", 0, HIGHLIGHT_COLORS[2], undefined]);
  assert.equal(doc.selectedAnnot?.color, HIGHLIGHT_COLORS[2]);
  doc.writeOnSelected();
  assert.equal(doc.draft?.annotId, "0:0");
  doc.updateDraft("why this matters");
  await doc.commitDraft();
  assert.deepEqual([last().type, last().index, last().contents, last().color], ["note", 0, "why this matters", undefined]);
  await env.flush();
  click(doc, 0, 130, 220);
  await doc.deleteSelectedAnnot();
  assert.deepEqual([last().type, last().index], ["deleteAnnot", 1]);
  assert.equal(doc.selectedAnnot, null);
  click(doc, 0, 500, 700);
  assert.equal(doc.selectedAnnot, null);
});

test("two quick deletes remove the two marks that were clicked", async () => {
  const waiting: Array<() => void> = [];
  const { fake, doc } = await marked({ edit: () => new Promise((done) => waiting.push(() => done({ changed: [0], dirty: true, canUndo: true }))) });
  const first = doc.deleteAnnot("0:1");
  const second = doc.deleteAnnot(doc.annots.find((annot) => annot.kind === "square")!.id);
  await settle();
  waiting[0]();
  await first;
  await settle();
  waiting[1]();
  await second;
  assert.deepEqual(fake.named("edit").map((call) => opOf(call).index), [1, 1], "the square moved up when the drawing went");
});

test("a shape is dragged once it is selected, and dragging over it before that selects text", async () => {
  const { fake, doc } = await marked({ selectText: () => ({ text: "words", rects: [[100, 320, 60, 12]] }) });
  doc.pointerDown(touch(0, 105, 310));
  doc.pointerMove(touch(0, 160, 330));
  doc.pointerUp(touch(0, 160, 330, { pressed: false }));
  await doc.flushSelection();
  assert.equal(doc.selectedAnnot, null);
  assert.equal(doc.selection?.text, "words");
  click(doc, 0, 140, 320);
  doc.pointerDown(touch(0, 140, 320));
  doc.pointerMove(touch(0, 200, 380));
  doc.pointerUp(touch(0, 200, 380, { pressed: false }));
  await settle();
  const move = opOf(fake.named("edit").at(-1));
  assert.deepEqual([move.type, move.index, Math.round((move.rect as { x: number }).x)], ["moveAnnot", 2, 160]);
});

test("a note opens from its pin, saves what was typed when you click away and never leaves a stray one", async () => {
  const { fake, env, doc } = await marked();
  const last = () => opOf(fake.named("edit").at(-1));
  doc.setTool("note");
  click(doc, 0, 598, 110);
  assert.equal(doc.focusedNote, "0:3", "the note tool opens a note that is already there");
  assert.equal(doc.draft, null);
  click(doc, 0, 200, 650);
  assert.equal(doc.focusedNote, null);
  assert.equal(doc.draft, null, "that click only closed the note");
  assert.equal(fake.named("edit").length, 0);
  doc.setTool("select");
  click(doc, 0, 598, 110);
  doc.openNote("0:3", true);
  doc.updateDraft("remember the milk");
  click(doc, 0, 200, 650);
  await settle();
  assert.deepEqual([last().type, last().index, last().contents], ["note", 3, "remember the milk"]);
  assert.equal(doc.draft, null);
  await env.flush();
  const edits = fake.named("edit").length;
  doc.openNote("0:3", true);
  doc.updateDraft("   ");
  await doc.commitDraft();
  doc.openNote("0:3", true);
  doc.updateDraft("changed");
  doc.escape();
  assert.equal(doc.draft, null);
  assert.equal(doc.focusedNote, "0:3", "Escape leaves the note open for reading first");
  doc.escape();
  assert.equal(doc.focusedNote, null);
  assert.equal(fake.named("edit").length, edits, "an emptied or cancelled edit changes nothing");
  await doc.deleteAnnot("0:3");
  assert.equal(last().type, "deleteAnnot");
});

test("a note's marker opens it, and dragging it moves the note as one edit", async () => {
  const { fake, doc } = await marked();
  doc.pointerDown(touch(0, 598, 110));
  doc.pointerMove(touch(0, 599, 111));
  doc.pointerUp(touch(0, 599, 111, { pressed: false }));
  assert.equal(doc.focusedNote, "0:3");
  doc.escape();
  doc.pointerDown(touch(0, 598, 110));
  doc.pointerMove(touch(0, 540, 160));
  assert.deepEqual([doc.pinDrag?.id, doc.pinDrag?.at.y], ["0:3", 160], "the marker follows the pointer");
  doc.pointerUp(touch(0, 540, 160, { pressed: false }));
  await settle();
  const moves = fake.named("edit").map(opOf);
  assert.deepEqual(moves.map(({ type, index, rect }) => [type, index, rect]), [["moveAnnot", 3, { x: 588, y: 150, w: 20, h: 20 }]], "along the margin its marker sits in");
  assert.deepEqual([doc.pinDrag, doc.focusedNote, doc.selection], [null, null, null]);
  doc.pointerDown(touch(0, 598, 110));
  doc.pointerMove(touch(0, 500, 400));
  assert.equal(doc.escape(), true);
  doc.pointerUp(touch(0, 500, 400, { pressed: false }));
  await settle();
  assert.equal(fake.named("edit").length, 1, "Escape puts it back");
});

test("a stroke begun right after picking a tool is never lost, and a press on a control never draws", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("rect");
  doc.blockCanvasPointer();
  doc.pointerDown(touch(0, 100, 100));
  assert.equal(doc.drawing, null, "the press on the control isn't the page's");
  for (let tick = 0; tick < 8; tick++) env.services.now();
  doc.pointerMove(touch(0, 120, 120, { pressed: false }));
  doc.pointerDown(touch(0, 120, 120));
  assert.ok(doc.drawing, "the next one is");
});

async function moving() {
  const { env, doc, fake } = await opened("file:///x/a.pdf", { open: () => ({ docId: "d1", pages: Array.from({ length: 40 }, () => LETTER), title: "Long" }) }, { stillness: () => false });
  view(doc);
  await env.flush();
  const tick = () => {
    const due = [...env.queue.values()];
    env.queue.clear();
    for (const run of due) run();
  };
  return { env, doc, fake, tick };
}

test("zooming glides to the same place an instant zoom lands, with the middle held still", async () => {
  const still = await opened("file:///x/a.pdf", { open: () => ({ docId: "d1", pages: Array.from({ length: 40 }, () => LETTER), title: "Long" }) });
  view(still.doc);
  await still.env.flush();
  const { env, doc, tick } = await moving();
  const from = doc.layout().zoom;
  for (const each of [still.doc, doc]) for (let press = 0; press < 3; press++) each.zoomStep(1);
  assert.equal(doc.isGliding(), true);
  const zooms = [doc.layout().zoom];
  const middle = () => toPage(doc.layout(), { x: doc.scroll.x + doc.viewport.width / 2, y: doc.scroll.y + doc.viewport.height / 3 });
  const held = middle();
  for (let frame = 0; frame < 200 && doc.isGliding(); frame++) {
    tick();
    zooms.push(doc.layout().zoom);
    assert.ok(Math.abs(middle().point.y - held.point.y) < 3, `frame ${frame} slid to ${middle().point.y} from ${held.point.y}`);
  }
  assert.ok(zooms.length > 6, "it moves in steps");
  assert.ok(zooms.every((zoom, at) => at === 0 || zoom >= zooms[at - 1] - 1e-3), "and never past its goal");
  assert.ok(zooms[0] < from * 1.05, "from where it was");
  await env.flush();
  assert.deepEqual([doc.layout().zoom, doc.scroll], [still.doc.layout().zoom, still.doc.scroll]);
});

test("turning pages quickly adds up, and the wheel or a press takes over at once", async () => {
  const { env, doc, tick } = await moving();
  for (let press = 0; press < 5; press++) {
    doc.stepPage(1);
    tick();
  }
  assert.equal(doc.page, 5, "the counter is ahead of the paper");
  const mid = doc.scroll.y;
  await env.flush();
  for (let frame = 0; frame < 200 && doc.isGliding(); frame++) tick();
  assert.ok(doc.scroll.y > mid);
  assert.equal(doc.scroll.y, doc.pageScroll(doc.layout(), 5));
  doc.stepPage(1);
  tick();
  doc.yieldScroll();
  const { y } = doc.scroll;
  await env.flush();
  assert.equal(doc.scroll.y, y, "it stops where it is");
});

test("Back returns to the exact spot a jump left, and Forward goes there again", async () => {
  const { env, doc, tick } = await moving();
  const rest = async () => {
    for (let frame = 0; frame < 300 && doc.isGliding(); frame++) tick();
    await env.flush();
  };
  doc.scrollTo({ x: doc.scroll.x, y: 1234 });
  const left = { ...doc.scroll };
  doc.jumpTo(30, 200);
  assert.equal(doc.page, 30);
  assert.ok(doc.scroll.y < pageRect(doc.layout(), 30).y, "it arrives from above");
  await rest();
  const there = { ...doc.scroll };
  assert.equal(doc.trail.forward, null);
  doc.retrace(-1);
  await rest();
  assert.ok(Math.abs(doc.scroll.y - left.y) < 1, `${doc.scroll.y} is not ${left.y}`);
  doc.retrace(1);
  await rest();
  assert.ok(Math.abs(doc.scroll.y - there.y) < 1);
  doc.retrace(-1);
  doc.retrace(1);
  doc.retrace(-1);
  await rest();
  assert.ok(Math.abs(doc.scroll.y - left.y) < 1, "quick presses end where the last one points");
  doc.stepPage(1);
  assert.ok(doc.trail.forward, "turning one page isn't a jump");
});

test("opening Find again looks for the word that is still in it", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.openFind();
  doc.setQuery("paper");
  await env.flush();
  doc.closeFind();
  const asked = fake.named("find").length;
  doc.openFind();
  assert.equal(doc.find.done, false, "it isn't 'No matches' before it looked");
  await env.flush();
  assert.equal(fake.named("find").length, asked + 1);
});

test("the swatch that's ringed is the color a line is drawn in", async () => {
  const { doc } = await opened();
  assert.equal(doc.markSwatches().value, doc.color);
  doc.setTool("underline");
  const { colors, value, pick } = doc.markSwatches();
  assert.equal(value, "#e5484d", "yellow lines can't be read on paper");
  assert.ok(colors.includes(value));
  pick(colors[1]);
  assert.equal(doc.markSwatches().value, colors[1]);
  pick(value);
  assert.equal(doc.markSwatches().value, value);
  doc.setTool("highlight");
  assert.equal(doc.markSwatches().value, "#ffd400", "and a highlight is still yellow");
});

test("an open sidebar covers no page, in any layout, at any width", async () => {
  for (const width of [520, 640, 800, 1018, 1400]) {
    for (const mode of ["auto", "fitWidth", "fitPage"] as const) {
      for (const perRow of [1, 2, 4] as const) {
        const { env, doc } = await opened("file:///x/a.pdf", { open: () => ({ docId: "d1", pages: Array.from({ length: 12 }, () => LETTER), title: "Long" }) });
        doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: width, viewportHeight: 700, scaleFactor: 2 });
        await env.flush();
        doc.setPerRow(perRow);
        doc.setZoomMode(mode);
        doc.goToPage(5);
        const { page } = doc;
        const alone = { zoom: doc.layout().zoom, x: pageRect(doc.layout(), page).x, y: doc.scroll.y };
        doc.toggleSidebar();
        const room = width - SIDEBAR_COVER >= 300 ? SIDEBAR_COVER : 0;
        for (let at = 0; at < 4; at++) assert.ok(pageRect(doc.layout(), at).x - doc.scroll.x >= room, `${width} ${mode} ${perRow}: page ${at} is at ${pageRect(doc.layout(), at).x - doc.scroll.x}`);
        assert.equal(doc.page, page, "the same page is on screen");
        doc.toggleSidebar();
        assert.equal(doc.layout().zoom, alone.zoom);
        assert.ok(Math.abs(doc.scroll.y - alone.y) < 1, `${doc.scroll.y} was ${alone.y}`);
      }
    }
  }
});

test("a page zoomed past the window can still be scrolled out from under the sidebar", async () => {
  const { env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setZoom(3);
  doc.toggleSidebar();
  doc.scrollTo({ x: 0, y: doc.scroll.y });
  assert.ok(pageRect(doc.layout(), 0).x >= SIDEBAR_COVER);
  doc.scrollTo({ x: 1e6, y: doc.scroll.y });
  const { x, w } = pageRect(doc.layout(), 0);
  assert.ok(x + w - doc.scroll.x <= doc.viewport.width);
});

test("Read keeps its place when the sidebar narrows the column", async () => {
  const { doc } = await opened("file:///x/a.pdf", { flow: () => ({ blocks: [0, 1, 2].map((page) => ({ kind: "paragraph", page, text: "words and more words ".repeat(120) })) }) });
  view(doc);
  await doc.setMode("read");
  doc.goToPage(1);
  const { page } = doc;
  doc.toggleSidebar();
  assert.deepEqual([doc.beside, doc.side], [800 - SIDEBAR_COVER, SIDEBAR_COVER]);
  assert.equal(doc.page, page);
  assert.equal(doc.readRun.first, page);
});

test("the sidebar and the page point at the same note", async () => {
  const { env, doc } = await marked({ annots: () => ({ annots: [...MARKED.annots, { page: 2, index: 0, kind: "text", rect: [300, 600, 20, 20], contents: "far away" }] }) });
  doc.selectMark("2:0");
  assert.equal(doc.focusedNote, "2:0");
  assert.equal(doc.page, 2);
  const pin = pageRect(doc.layout(), 2);
  const y = pin.y + 600 * doc.layout().zoom - doc.scroll.y;
  assert.ok(y > doc.inset && y < doc.viewport.height, "its pin is on screen");
  await env.flush();
  doc.pointerMove(touch(0, 598, 110, { pressed: false }));
  assert.equal(doc.hoveredNote, "0:3");
  doc.pointerMove(touch(0, 30, 700, { pressed: false }));
  assert.equal(doc.hoveredNote, null);
  doc.selectMark("0:0");
  assert.equal(doc.selectedAnnot?.kind, "highlight");
  assert.equal(doc.focusedNote, null);
});

test("a dropped image is placed where it fell, selected, and can be moved, removed and undone", async () => {
  let images = [{ id: "im1", rect: [200, 250, 120, 80] }];
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    insertImage: () => ({ changed: [0], dirty: true, canUndo: true, imageId: "im1", rect: [200, 250, 120, 80] }),
    placed: () => ({ images, redactions: [] }),
    undo: () => ({ changed: [0], dirty: false, canUndo: false, canRedo: true }),
  });
  view(doc);
  await env.flush();
  const spot = pageRect(doc.layout(), 0);
  const local = { localX: spot.x + 260 * doc.layout().zoom, localY: spot.y + 290 * doc.layout().zoom - doc.scroll.y };
  doc.dragFiles({ phase: "over", count: 1, extensions: ["png"], ...local });
  assert.equal(doc.drop?.phase, "over");
  assert.equal(doc.drop?.phase === "over" && doc.drop.kind, "image");
  doc.dragFiles({ phase: "left", count: 0, extensions: [], localX: 0, localY: 0 });
  assert.equal(doc.drop, null);
  await doc.dropFiles({ paths: ["/Users/me/cat.png"], ...local });
  const sent = fake.named("insertImage")[0].params as { page: number; imagePath: string; at: number[] };
  assert.deepEqual([sent.page, sent.imagePath], [0, "/Users/me/cat.png"]);
  assert.ok(Math.abs(sent.at[0] - 260) < 0.01 && Math.abs(sent.at[1] - 290) < 0.01);
  assert.deepEqual([doc.selectedAnnot?.source, doc.selectedAnnot?.id, doc.selectedAnnot?.path], ["image", "im1", "/Users/me/cat.png"]);
  doc.pointerDown(touch(0, 260, 290));
  doc.pointerMove(touch(0, 300, 330));
  doc.pointerUp(touch(0, 300, 330, { pressed: false }));
  await settle();
  const move = opOf(fake.named("edit").at(-1));
  const to = move.rect as { x: number; y: number; w: number; h: number };
  assert.deepEqual([move.type, move.imageId, ...[to.x, to.y, to.w, to.h].map(Math.round)], ["moveImage", "im1", 240, 290, 120, 80]);
  images = [{ id: "im1", rect: [240, 290, 120, 80] }];
  await doc.deleteSelectedAnnot();
  assert.equal(opOf(fake.named("edit").at(-1)).type, "deleteImage");
  await doc.undo();
  click(doc, 0, 300, 330);
  await settle();
  assert.equal(doc.selectedAnnot?.source, "image", "an image is found again by clicking it");
});

test("a redaction made this session can be selected and taken away", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    placed: () => ({ images: [], redactions: [{ step: 7, rects: [[100, 400, 200, 20]] }] }),
    dropRedaction: () => ({ changed: [0], dirty: true, canUndo: true }),
  });
  view(doc);
  await env.flush();
  click(doc, 0, 150, 410);
  await settle();
  assert.equal(doc.selectedAnnot?.source, "redaction");
  await doc.deleteSelectedAnnot();
  assert.equal(fake.named("dropRedaction")[0].params.step, 7);
  assert.equal(doc.selectedAnnot, null);
});

test("a dropped PDF asks what to do, and its pages go in at the gap", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    insertPdf: () => ({ pages: [LETTER, LETTER, LETTER, LETTER, LETTER], changed: [0, 1, 2, 3, 4], dirty: true, canUndo: true }),
  });
  view(doc);
  await env.flush();
  const second = pageRect(doc.layout(), 1);
  await doc.dropFiles({ paths: ["/b.pdf", "/notes.docx"], localX: second.x + 20, localY: second.y + 8 - doc.scroll.y });
  assert.deepEqual(env.opened, ["file:///notes.docx"], "what the viewer can't use opens in a tab");
  assert.equal(doc.drop?.phase, "choose");
  const slot = doc.drop?.phase === "choose" ? doc.drop.slot : -1;
  assert.equal(slot, 1);
  assert.equal(fake.named("insertPdf").length, 0, "nothing happens before a choice");
  assert.equal(doc.escape(), true);
  assert.equal(doc.drop, null);
  assert.equal(await doc.insertPdfs(["/b.pdf"], slot), true);
  assert.deepEqual([fake.named("insertPdf")[0].params.path, fake.named("insertPdf")[0].params.at], ["/b.pdf", 1]);
  assert.equal(doc.sizes.length, 5);
  assert.equal(doc.page, 1);
});

test("adding, removing and undoing pages keeps every surviving page on screen", async () => {
  const pagesOf = (count: number) => Array.from({ length: count }, () => LETTER);
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    renderThumbnail: (params) => ({ path: `/thumb/${params.page}.png`, w: 100, h: 130 }),
    edit: (params) => ({ pages: pagesOf(opIn(params).type === "deletePages" ? 2 : 4), changed: [0, 1, 2, 3], dirty: true, canUndo: true }),
    undo: () => ({ pages: pagesOf(3), changed: [0, 1, 2], dirty: false, canUndo: false, canRedo: true }),
    redo: () => ({ pages: pagesOf(2), changed: [0, 1], dirty: true, canUndo: true }),
  });
  view(doc);
  await env.flush();
  for (const page of [0, 1, 2]) land(fake, doc, page);
  await doc.requestThumbs(0, 3);
  await env.flush();
  const second = doc.previewsFor(1)[0]?.path;
  assert.ok(second);
  await doc.deletePages([0]);
  assert.equal(doc.sizes.length, 2);
  assert.equal(doc.previewsFor(0)[0]?.path, second, "page 2 is page 1 now and shows its own pixels");
  assert.equal(doc.thumbs.get(0)?.path, "/thumb/1.png");
  await doc.undo();
  assert.equal(doc.previewsFor(1)[0]?.path, second);
  await doc.redo();
  assert.equal(doc.previewsFor(0)[0]?.path, second);
});

test("an undone stroke leaves the screen at once and Read refreshes its text after an edit", async () => {
  let version = 0;
  const { fake, env, doc } = await opened("file:///x/a.pdf", {
    undo: () => ({ changed: [0], dirty: false, canUndo: false, canRedo: true }),
    flow: () => ({ blocks: [{ kind: "paragraph", text: `version ${++version}`, page: 0 }] }),
  });
  view(doc);
  await env.flush();
  draw(doc, 10);
  await settle();
  assert.equal(doc.pendingOverlays.length, 1);
  await doc.undo();
  assert.equal(doc.pendingOverlays.length, 0);
  await doc.setMode("read");
  assert.equal(doc.flow?.[0].text, "version 1");
  await doc.redo();
  await settle();
  assert.equal(doc.flow?.[0].text, "version 2");
  assert.equal(fake.named("flow").length, 2);
});

const LINE_TEXT = "the directors and officers";
const WORDS = {
  text: LINE_TEXT,
  chars: [...LINE_TEXT].map((ch, i) => ({ ch, rect: { x: 100 + i * 8, y: 100, w: 8, h: 14 } })),
  lines: [{ rect: { x: 100, y: 100, w: LINE_TEXT.length * 8, h: 14 }, start: 0, end: LINE_TEXT.length }],
};

const drawn = (doc: DocumentStore, tool: Tool, from: [number, number], to: [number, number], shift = false) => {
  doc.setTool(tool);
  doc.pointerDown(touch(0, ...from));
  doc.pointerMove({ ...touch(0, ...to), shift });
  doc.pointerUp(touch(0, ...to, { pressed: false }));
};

test("each shape is drawn live, sent with its style and leaves Select active", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.applyStyle({ stroke: "#e03131", fill: "#ffc9c9", width: 4, line: "dashed", edges: "sharp", opacity: 0.5 });
  doc.setTool("rect");
  assert.equal(doc.sketching, true);
  doc.pointerDown(touch(0, 100, 100));
  doc.pointerMove(touch(0, 220, 180));
  assert.deepEqual([doc.drawing?.shape, doc.drawing?.to], ["rect", { x: 220, y: 180 }]);
  doc.pointerUp(touch(0, 220, 180, { pressed: false }));
  await settle();
  const last = () => opOf(fake.named("edit").at(-1));
  assert.deepEqual([last().type, last().kind, last().rect, last().color, last().fillColor, last().width, last().opacity], ["shape", "rect", { x: 100, y: 100, w: 120, h: 80 }, "#e03131", "#ffc9c9", 4, 0.5]);
  assert.equal((last().dash as number[]).length, 2);
  assert.equal(doc.tool, "select");
  drawn(doc, "diamond", [100, 100], [200, 200]);
  await settle();
  assert.deepEqual([last().kind, last().subject, (last().points as unknown[]).length], ["polygon", "Diamond", 4]);
  doc.toggleLock();
  drawn(doc, "arrow", [300, 300], [360, 304], true);
  await settle();
  assert.equal(last().kind, "arrow");
  assert.ok(Math.abs((last().end as number[])[1] - 300) < 1e-6, "Shift keeps it level");
  assert.equal(doc.tool, "arrow", "a locked tool stays");
  const before = fake.named("edit").length;
  doc.pointerDown(touch(0, 100, 100));
  doc.pointerUp(touch(0, 100, 100, { pressed: false }));
  await settle();
  assert.equal(fake.named("edit").length, before, "a click draws nothing");
});

test("a view whose size never arrives is asked again, and only until it answers", async () => {
  const { env, doc } = await opened();
  doc.bind("view", () => {});
  await env.flush();
  assert.ok(doc.asks > 0 && doc.asks <= 12, `${doc.asks}`);
  view(doc);
  const asks = doc.asks;
  doc.bind("view", () => {});
  await env.flush();
  assert.equal(doc.asks, asks);
});

test("a release that never arrives is taken from the next move", async () => {
  const { fake, env, doc } = await opened();
  view(doc);
  await env.flush();
  doc.setTool("rect");
  doc.pointerDown(touch(0, 100, 100));
  doc.pointerMove(touch(0, 220, 180));
  doc.pointerMove(touch(0, 400, 400, { pressed: false }));
  await settle();
  assert.deepEqual(opOf(fake.named("edit").at(-1)).points === undefined, false);
  assert.equal(doc.drawing, null);
  const xs = (opOf(fake.named("edit").at(-1)).points as number[][]).map(([x]) => x);
  assert.equal(Math.max(...xs), 220, "it ends where the button was last down");
});

test("one pass of the eraser removes everything it touched in one edit", async () => {
  const { fake, doc } = await marked();
  doc.setTool("eraser");
  doc.pointerDown(touch(0, 140, 220));
  doc.pointerMove(touch(0, 140, 320));
  assert.deepEqual([...(doc.erasing?.indexes ?? [])], [1, 2]);
  doc.pointerUp(touch(0, 140, 320, { pressed: false }));
  await settle();
  const edits = fake.named("edit").map(opOf);
  assert.deepEqual(edits.map((op) => [op.type, op.indexes]), [["deleteAnnots", [1, 2]]]);
  assert.equal(doc.erasing, null);
});

test("the hand drags the page and never touches a mark", async () => {
  const { fake, doc } = await marked();
  doc.setTool("hand");
  const top = doc.scroll.y;
  doc.startPan(300, 400);
  assert.equal(doc.panning, true);
  doc.movePan(300, 250);
  doc.pointerDown(touch(0, 140, 220));
  doc.pointerUp(touch(0, 140, 220, { pressed: false }));
  assert.equal(doc.panning, false);
  assert.equal(doc.scroll.y, top + 150);
  assert.equal(doc.selectedAnnot, null);
  assert.equal(fake.named("edit").length, 0);
});

test("a selected shape takes its own style, nudges as one edit and resizes from a corner", async () => {
  const styled = { kind: "rect", color: "#e5484d", fillColor: null, width: 2, dash: [], opacity: 1, subject: "Rectangle", fontSize: null, strokes: [] };
  const { fake, env, doc } = await marked({ annotStyle: () => styled });
  click(doc, 0, 102, 320);
  await settle();
  assert.deepEqual([doc.selectedAnnot?.style?.shape, doc.selectedAnnot?.style?.width], ["rect", 2]);
  doc.applyStyle({ line: "dotted" });
  await settle();
  const last = () => opOf(fake.named("edit").at(-1));
  assert.deepEqual([last().type, last().index, (last().dash as number[]).length], ["restyle", 2, 2]);
  const before = fake.named("edit").length;
  for (let i = 0; i < 3; i++) assert.equal(doc.nudge(10, 0), true);
  assert.equal(fake.named("edit").length, before, "keys in a row wait for the last one");
  await env.flush();
  assert.equal(fake.named("edit").length, before + 1);
  assert.deepEqual([last().type, (last().rect as { x: number }).x], ["moveAnnot", 130]);
  doc.clearSelection();
  assert.equal(doc.nudge(1, 0), !!doc.selectedAnnot);
});

test("an image follows the pointer and lands at the size it was dragged to", async () => {
  const { fake, doc } = await marked({ insertImage: () => ({ changed: [0], dirty: true, canUndo: true, imageId: "im1", rect: [100, 100, 120, 80] }) });
  doc.startImage("/Users/me/cat.png");
  doc.pointerMove(touch(0, 100, 600, { pressed: false }));
  assert.deepEqual(doc.imageGhost?.at, { x: 100, y: 600 });
  doc.pointerDown(touch(0, 100, 600));
  doc.pointerMove(touch(0, 220, 690));
  doc.pointerUp(touch(0, 220, 690, { pressed: false }));
  await settle();
  const sent = fake.named("insertImage")[0].params as { imagePath: string; rect: unknown; contain: unknown };
  assert.deepEqual([sent.imagePath, sent.contain], ["/Users/me/cat.png", true]);
  assert.equal(doc.imageGhost, null);
  doc.startImage("/Users/me/cat.png");
  assert.equal(doc.escape(), true);
  assert.equal(doc.imageGhost, null);
});

test("a note over words becomes a wash on those words, and a new one is anchored to them", async () => {
  const { fake, env, doc } = await marked({ textPage: () => WORDS, annots: () => ({ annots: [{ page: 0, index: 0, kind: "text", rect: [140, 98, 20, 20], color: "#ffd400", contents: "who?" }, { page: 0, index: 1, kind: "text", rect: [148, 100, 20, 20], color: "#ffd400", contents: "why?" }] }) });
  await env.flush();
  doc.notes();
  await settle();
  const [first, second] = doc.shownOn(0);
  assert.equal(doc.isWashed(first) && doc.isWashed(second), true);
  assert.equal(first.rects[0].x, 132, "the wash covers the whole word");
  assert.ok(first.rects[0].h <= 16 && first.rects[0].x + first.rects[0].w <= 100 + LINE_TEXT.length * 8);
  doc.setTool("note");
  click(doc, 0, 260, 107);
  assert.ok(doc.draft, "the note opens before the page's text is read");
  await settle();
  assert.equal(doc.draft?.rects.length, 1);
  doc.updateDraft("which ones?");
  await doc.commitDraft();
  const sent = opOf(fake.named("edit").at(-1));
  assert.deepEqual([sent.type, sent.contents, (sent.rects as unknown[]).length], ["highlight", "which ones?", 1]);
});

test("resolving a note hides it from the page, keeps it listed and can be undone", async () => {
  const { fake, doc } = await marked();
  doc.openNote("0:3");
  await doc.resolveNote("0:3", true);
  assert.deepEqual([opOf(fake.named("edit").at(-1)).type, opOf(fake.named("edit").at(-1)).index, opOf(fake.named("edit").at(-1)).resolved], ["resolve", 3, true]);
  assert.equal(doc.focusedNote, null);
});

test("words selected in Read copy, search beside the tab, and mark the page they came from", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", { textPage: () => WORDS, flow: () => ({ blocks: [{ kind: "paragraph", page: 0, text: LINE_TEXT }] }) });
  view(doc);
  await doc.setMode("read");
  const start = LINE_TEXT.indexOf("directors");
  const part = { order: 1, start, end: start + 13, text: "directors and" };
  doc.setReadSelection({ text: part.text, parts: [part], x: 0, y: 0, width: 80, height: 20, pressed: false });
  assert.equal(await doc.copySelection(false), true);
  assert.equal(env.copied.at(-1), "directors and");
  await doc.searchSelection();
  assert.deepEqual(env.searched, [["tab-1", "directors and"]]);
  doc.setReadSelection({ text: part.text, parts: [part], x: 0, y: 0, width: 80, height: 20, pressed: false });
  await doc.highlightRead();
  const sent = opOf(fake.named("edit").at(-1));
  assert.deepEqual([sent.type, sent.page], ["highlight", 0]);
  const [rect] = sent.rects as Array<{ x: number; w: number }>;
  assert.deepEqual([rect.x, rect.w], [100 + start * 8, 13 * 8]);
});

test("Compress estimates every level once and sends a target size", async () => {
  const { fake, doc } = await opened("file:///x/a.pdf", { estimateCompression: (params) => ({ originalBytes: 1000, compressedBytes: params.level === "extreme" ? 200 : 600 }), compressPdf: (params) => ({ path: params.destPath, originalBytes: 1000, compressedBytes: 450 }) }, { chooseSavePath: async () => "/x/small.pdf" });
  void doc.needEstimates();
  void doc.needEstimates();
  await settle();
  assert.equal(fake.named("estimateCompression").length, 3);
  assert.deepEqual(doc.estimates.get("extreme"), { state: "ready", before: 1000, after: 200 });
  await doc.compressPdf({ level: "recommended", targetBytes: 512000 });
  assert.equal(fake.named("compressPdf")[0].params.targetBytes, 512000);
  const old = await opened("file:///x/a.pdf", { estimateCompression: () => { throw new Error("unknown method"); } });
  await old.doc.needEstimates();
  assert.equal(old.doc.estimates.get("low")?.state, "failed", "an older engine just shows no estimate");
  assert.equal(old.doc.problem, null);
});

test("custom shortcuts are saved, take a key from its old owner and reset", async () => {
  const { env, doc } = await opened();
  const { registry } = doc;
  registry.bindKey("tool.rect", "m");
  assert.deepEqual(registry.bindings, { "tool.rect": ["m"], "tool.highlight": [] });
  await env.flush();
  assert.match(JSON.stringify([...env.prefs.values()]), /tool\.rect/);
  registry.restoreKeys("tool.highlight");
  assert.deepEqual(registry.bindings, { "tool.rect": [] });
  registry.restoreKeys(null);
  assert.deepEqual(registry.bindings, {});
});

const LINKED = {
  links: [
    { rect: [100, 100, 80, 14], kind: "page", page: 2, top: 300 },
    { rect: [100, 130, 80, 14], kind: "uri", uri: "https://ardia.dev/a?b=c#d" },
    { rect: [100, 160, 80, 14], kind: "uri", uri: "www.ardia.dev/docs" },
    { rect: [100, 190, 80, 14], kind: "uri", uri: "mailto:sam%40ardia.dev?subject=Hi" },
    { rect: [100, 220, 80, 14], kind: "other", action: "javascript" },
  ],
};
const linked = (extra: Record<string, Handler> = {}, overrides: Partial<Services> = {}) => opened("file:///x/a.pdf", { links: (params) => (params.page === 0 ? LINKED : { links: [] }), ...extra }, overrides);

test("a click on a link in the page opens it, and nothing on the way swallows the click", async () => {
  const { env, doc } = await linked();
  view(doc);
  await env.flush();
  doc.pointerMove(touch(0, 120, 137, { pressed: false }));
  assert.equal(doc.hoveredLink, true, "a link shows the hand");
  doc.pointerMove(touch(0, 300, 137, { pressed: false }));
  assert.equal(doc.hoveredLink, false);
  doc.pointerDown(touch(0, 120, 137));
  doc.pointerMove(touch(0, 121, 138));
  doc.pointerUp(touch(0, 121, 138, { pressed: false }));
  await settle();
  assert.deepEqual(env.opened, ["https://ardia.dev/a?b=c#d"], "a slightly shaky click still opens it");
  click(doc, 0, 120, 167);
  await settle();
  assert.equal(env.opened.at(-1), "https://www.ardia.dev/docs");
  click(doc, 0, 120, 197);
  await settle();
  assert.deepEqual([env.copied.at(-1), doc.notice?.text], ["sam@ardia.dev", "Copied sam@ardia.dev"]);
  doc.pointerDown(touch(0, 120, 137));
  doc.pointerMove(touch(0, 170, 137));
  doc.pointerUp(touch(0, 170, 137, { pressed: false }));
  await settle();
  assert.equal(env.opened.length, 2, "dragging over a link selects its words");
  doc.blockCanvasPointer();
  click(doc, 0, 120, 137);
  assert.equal(env.opened.length, 2, "a press on the toolbar never reaches the link under it");
  await env.flush();
  for (let i = 0; i < 40; i++) env.services.now();
  click(doc, 0, 120, 137);
  await settle();
  assert.equal(env.opened.length, 3);
});

test("a link inside the PDF lands on its destination, not just its page", async () => {
  const { env, doc } = await linked();
  view(doc);
  await env.flush();
  click(doc, 0, 120, 107);
  await settle();
  const layout = doc.layout();
  assert.equal(doc.page, 2);
  assert.ok(Math.abs(doc.scroll.y + doc.inset + 12 - (pageRect(layout, 2).y + 300 * layout.zoom)) < 1);
});

test("a link pressed before its page's links have arrived still opens", async () => {
  let answer: (value: unknown) => void = () => {};
  const { env, doc } = await linked({ links: () => new Promise((done) => { answer = done; }) });
  view(doc);
  await env.flush();
  click(doc, 0, 120, 137);
  answer(LINKED);
  await settle();
  assert.deepEqual(env.opened, ["https://ardia.dev/a?b=c#d"]);
});

test("a link that failed to load is asked for again", async () => {
  let asks = 0;
  const { env, doc } = await linked({ links: () => { if (++asks === 1) throw new Error("busy"); return LINKED; } });
  view(doc);
  await env.flush();
  await doc.loadLinks(0);
  assert.equal(doc.links.get(0)?.length, 5);
});

test("a shape around a link doesn't block it, but a highlight on it stays selectable", async () => {
  const { env, doc } = await linked({ annots: () => ({ annots: [{ page: 0, index: 0, kind: "square", rect: [80, 90, 200, 70], color: "#e5484d", contents: "" }, { page: 0, index: 1, kind: "highlight", rect: [100, 160, 80, 14], lines: [[100, 160, 80, 14]], color: "#ffd400", contents: "" }] }) });
  view(doc);
  await env.flush();
  click(doc, 0, 120, 137);
  await settle();
  assert.equal(env.opened.length, 1);
  click(doc, 0, 120, 167);
  await settle();
  assert.deepEqual([env.opened.length, doc.selectedAnnot?.kind], [1, "highlight"]);
});

test("the hand opens a link it clicks and drags past one without opening it", async () => {
  const { env, doc } = await linked();
  view(doc);
  await env.flush();
  doc.setTool("hand");
  const layout = doc.layout();
  const at = { x: pageRect(layout, 0).x + 120 * layout.zoom - doc.scroll.x, y: pageRect(layout, 0).y + 137 * layout.zoom - doc.scroll.y };
  doc.startPan(at.x, at.y);
  doc.movePan(at.x, at.y - 80);
  doc.endPan(true);
  await settle();
  assert.equal(env.opened.length, 0);
  doc.scrollTo({ x: 0, y: -doc.inset });
  const back = pageRect(doc.layout(), 0);
  doc.startPan(back.x + 120 * layout.zoom - doc.scroll.x, back.y + 137 * layout.zoom - doc.scroll.y);
  doc.endPan(true);
  await settle();
  assert.equal(env.opened.length, 1);
});

test("a browser that refuses a link says so instead of doing nothing", async () => {
  const { env, doc } = await linked({}, { openUrl: async () => { throw new Error("there's no browser window open"); } });
  view(doc);
  await env.flush();
  click(doc, 0, 120, 137);
  await settle();
  assert.equal(doc.notice?.text, "Couldn't open that link");
});

test("linked words in Read offer to open their link", async () => {
  const { env, doc } = await linked({ textPage: () => WORDS, links: (params) => (params.page === 0 ? { links: [{ rect: [132, 98, 72, 18], kind: "uri", uri: "https://ardia.dev" }] } : { links: [] }), flow: () => ({ blocks: [{ kind: "paragraph", page: 0, text: LINE_TEXT }] }) });
  view(doc);
  await doc.setMode("read");
  const pick = (start: number, end: number) => doc.setReadSelection({ text: LINE_TEXT.slice(start, end), parts: [{ order: 1, start, end, text: LINE_TEXT.slice(start, end) }], x: 0, y: -1, width: 0, height: 0, pressed: false });
  pick(LINE_TEXT.indexOf("officers"), LINE_TEXT.length);
  await settle();
  assert.equal(doc.readLink, null);
  pick(0, LINE_TEXT.length);
  await settle();
  assert.equal(doc.readLink?.url, "https://ardia.dev");
  await doc.openReadLink();
  assert.deepEqual(env.opened, ["https://ardia.dev"]);
  assert.equal(doc.readSelection, null);
});

const PICTURED = { bodySize: 9, blocks: [...[0, 1, 2].map((page) => ({ kind: "paragraph", page, text: "word ".repeat(400) })), { kind: "formula", page: 2, text: "x = y", number: "(1)", region: { page: 2, rect: [40, 100, 120, 30] } }] };

test("equations are drawn in the reader's own ink, once, near the page being read", async () => {
  const { fake, env, doc } = await opened("file:///x/a.pdf", { flow: () => PICTURED, renderRegion: () => ({ path: "/c/eq.png", w: 480, h: 120 }) }, { themeInk: () => "#abcdefff" });
  view(doc);
  await doc.setMode("read");
  const formula = doc.flow!.at(-1)!;
  assert.equal(doc.cropFor(formula, 226), null);
  await settle();
  assert.deepEqual(doc.cropFor(formula, 226), { path: "/c/eq.png", whole: null });
  const [call] = fake.named("renderRegion");
  assert.deepEqual([call.params.ink, call.params.page, call.params.scale], ["#abcdef", 2, 4]);
  assert.equal(fake.named("renderRegion").length, 1);
  doc.setReadPaper("sepia");
  assert.equal(doc.cropFor(formula, 226), null, "another paper is another picture");
  await settle();
  assert.equal(fake.named("renderRegion").at(-1)?.params.ink, "#433422");
  await env.flush();
});

test("an engine without region pictures lends the whole page to cut them from", async () => {
  const { fake, doc } = await opened("file:///x/a.pdf", { flow: () => PICTURED, renderRegion: () => { throw new RpcError(-32601, "unknown method"); }, renderThumbnail: () => ({ path: "/c/page.bmp", w: 1400, h: 1800 }) });
  view(doc);
  await doc.setMode("read");
  const formula = doc.flow!.at(-1)!;
  doc.cropFor(formula, 226);
  await settle();
  doc.cropFor(formula, 226);
  await settle();
  assert.deepEqual(doc.cropFor(formula, 226), { path: "/c/page.bmp", whole: { w: 612, h: 792 } });
  assert.equal(fake.named("renderRegion").length, 1, "it asks once");
});

test("the page counter follows Read, and Page opens where reading stopped", async () => {
  const { doc } = await opened("file:///x/a.pdf", { flow: () => PICTURED });
  view(doc);
  await doc.setMode("read");
  const scroll = (scrollTop: number) => doc.noteReadScroll({ scrollTop, viewportWidth: 800, viewportHeight: 640 });
  const seen = [];
  for (let y = 0; y <= 3200; y += 40) {
    scroll(y);
    seen.push(doc.page);
  }
  assert.deepEqual([...new Set(seen)], [0, 1, 2]);
  await doc.setMode("page");
  assert.equal(doc.page, 2);
  assert.ok(Math.abs(doc.scroll.y - doc.pageScroll(doc.layout(), 2)) < 2);
});
