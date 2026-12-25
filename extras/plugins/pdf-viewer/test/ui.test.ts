import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import { initialConvertState } from "../src/convert.ts";
import { initialLayoutModalState } from "../src/layout-ops.ts";
import { inkOnPaper, keysLabel, paperIsDark, pageOn, paperStyle } from "../src/look.ts";
import { GlassWatch, drawsGlass, glassShown } from "../src/glass.ts";
import { cardsChanged, extractSelection, initialOrganizeState, movePath, organizeBlocker, toggleExtractPage } from "../src/organize.ts";
import { listedNotes, noteRowHeight } from "../src/note-list.ts";
import { OUTLINE_ROW, currentOutlineId, outlineRows } from "../src/outline.ts";
import { cropCommands, fitPlate, textLines } from "../src/plates.ts";
import { MEASURE_TAIL, READ_INSET, READ_TOP, STACK_WIDTH, estimatePage, measuredHeight, pictureSize, readColumn, readPill } from "../src/read.ts";
import { RUN_AHEAD, RUNWAY, advanceRun, exactRun, runBottom, runPageAt, startRun, unmeasured } from "../src/read-run.ts";
import type { Run, RunPages } from "../src/read-run.ts";
import { CLAIM_MS, claimPress, layerPress, pressIsClaimed } from "../src/press.ts";
import { MAX_SPACER, gridWindow, spacers, stackOf, stackWindow, thumbHeight, thumbPitch, thumbStack } from "../src/thumbs.ts";
import { DRAW_TOOLS } from "../src/draw.ts";
import { DENSITIES, MARKUP_TOOLS, MARK_TOOLS, densityFor, hiddenTools, mainBar, menuHeight, subBar, visibleTools } from "../src/toolbar.ts";
import type { BarLayout } from "../src/toolbar.ts";
import { BAR } from "../src/ui/tokens.ts";
import { PDF_TOOL_GROUPS, hubColumns, hubWidth, toolDetail } from "../src/tools.ts";
import { initialUi } from "../src/view-state.ts";

const LETTER = { w: 612, h: 792 };

test("the More menu fits a window of 900 at every width and scrolls in one of 480", () => {
  for (const density of DENSITIES) assert.ok(menuHeight(density, false) < 830, `${density} is ${menuHeight(density, false)}`);
  assert.ok(menuHeight("mini", false) > 480 - 70);
  assert.ok(menuHeight("mini", true) < menuHeight("mini", false));
});

test("a claimed press is taken once and expires", () => {
  claimPress(1000);
  assert.equal(pressIsClaimed(1000), true);
  assert.equal(pressIsClaimed(1000), false);
  claimPress(1000);
  assert.equal(pressIsClaimed(1000 + CLAIM_MS), false);
});

test("a button over the words keeps its press from the words and from the paper behind them", () => {
  let words = 0;
  claimPress();
  layerPress(() => ++words > 0);
  assert.equal(words, 0);
  assert.equal(pressIsClaimed(), true, "the paper must not take it for a press outside");
  layerPress(() => false);
  assert.equal(pressIsClaimed(), false, "a press on nothing reaches the paper");
  layerPress(() => ++words > 0);
  assert.equal(words, 1);
  assert.equal(pressIsClaimed(), true);
});

const WIDTHS = [380, 420, 520, 640, 720, 860, 1100, 1600];

test("a wide toolbar is the same width in Page and Read, so the switch stays under the pointer", () => {
  for (const density of ["roomy", "full"] as const) {
    for (const pages of [1, 120, 5364]) {
      const page = mainBar(density, pages, false);
      const read = mainBar(density, pages, true);
      assert.equal(page.width, read.width);
      for (const id of ["sidebar", "counter", "mode", "find", "tools", "save", "menu"]) assert.equal(page.centers[id], read.centers[id]);
    }
  }
});

test("every bar fits its window, and what doesn't is in the menu", () => {
  for (const width of WIDTHS) {
    for (const pages of [1, 25, 5364]) {
      const density = densityFor(width, pages);
      for (const reading of [false, true]) assert.ok(mainBar(density, pages, reading).width <= Math.max(width - 16, 380), `${density} ${width} ${pages} ${reading}`);
      assert.deepEqual([...visibleTools(density), ...hiddenTools(density)].sort(), [...MARKUP_TOOLS, "redact"].sort());
    }
    for (const single of [true, false]) for (const kind of ["draw", "marks"] as const) for (const docked of [true, false]) {
      const bar = subBar(kind, width, single, docked);
      assert.ok(bar.width <= Math.max(width - 16, 386), `${kind} ${single} ${docked} ${width}: ${bar.width}`);
      assert.equal("back" in bar.centers, single, "only the bar that replaced the other needs a way back");
      assert.ok(bar.centers.bars > 0);
      assert.equal("draw-style" in bar.centers, kind === "draw" && !docked, "Style is only there when its panel isn't");
    }
  }
  assert.deepEqual(subBar("draw", 1180, true, true).clusters.flat().sort(), [...DRAW_TOOLS].sort());
  assert.deepEqual(subBar("marks", 1180, true, true).clusters.flat(), MARK_TOOLS);
});

test("buttons in a cluster sit 2 points apart and clusters are always the same distance from each other", () => {
  const wide: Record<string, number> = { mode: 104, "zoom-fit": 48, "read-size": 48, mark: 180 };
  const gaps = ({ width, centers }: BarLayout, pages: number, short = false) => {
    const sizes = { ...wide, ...(short ? { "read-size": BAR.button } : {}), counter: 2 * `${pages}`.length * 8 + 27 } as Record<string, number>;
    const slots = Object.entries(centers).map(([id, center]) => ({ from: center - (sizes[id] ?? BAR.button) / 2, to: center + (sizes[id] ?? BAR.button) / 2 }));
    assert.deepEqual([slots[0].from, width - slots[slots.length - 1].to], [BAR.pad, BAR.pad]);
    return slots.slice(1).map((slot, index) => slot.from - slots[index].to);
  };
  const between = BAR.rule + 2 * BAR.gap;
  for (const density of DENSITIES) for (const reading of [false, true]) for (const gap of gaps(mainBar(density, 25, reading), 25, density === "compact")) assert.ok(gap === BAR.gap || gap === between, `${density} ${gap}`);
  for (const width of WIDTHS) for (const kind of ["draw", "marks"] as const) for (const single of [true, false]) for (const gap of gaps(subBar(kind, width, single, false), 25)) assert.ok(gap === BAR.gap || gap === between, `${kind} ${width} ${gap}`);
});

test("every tool in the hub opens a tab and section that exists", () => {
  const known: Record<string, string[]> = {
    organize: ["organize", "merge", "split", "extract"],
    security: ["compress", "repair", "ocr", "protect", "unlock"],
    convert: ["fromPdf", "toPdf"],
    layout: ["numbers", "watermark", "crop", "rotate"],
  };
  const sections = ["images", "docx", "xlsx", "pdfa", "markdown", "text"];
  const tools = PDF_TOOL_GROUPS.flatMap((group) => group.tools);
  assert.equal(new Set(tools.map((tool) => tool.id)).size, tools.length);
  for (const { target } of tools) {
    if ("action" in target) assert.ok(["sign", "redact", "draw", "blank-page", "new-pdf"].includes(target.action));
    else if (target.modal !== "compare") assert.ok(known[target.modal].includes(target.tab));
    if ("modal" in target && target.modal === "convert") assert.ok(sections.includes(target.section));
  }
  for (const [modal, tabs] of Object.entries(known)) {
    for (const tab of tabs) assert.ok(tools.some(({ target }) => "modal" in target && target.modal === modal && "tab" in target && target.tab === tab), `${modal} ${tab} is reachable`);
  }
  assert.ok(sections.includes(initialConvertState().section as string));
});

test("the hub lists every tool at every width", () => {
  const total = PDF_TOOL_GROUPS.reduce((sum, group) => sum + group.tools.length, 0);
  for (const width of [0, 500, 1400]) assert.equal(hubColumns(width).flat().reduce((sum, group) => sum + group.tools.length, 0), total);
  assert.ok(hubWidth(500) < hubWidth(1400));
  assert.equal(toolDetail("nope"), null);
  assert.match(toolDetail("merge") ?? "", /PDFs/);
});

test("the thumbnail window covers the view, keeps the scroll height and never walks the document", () => {
  const sizes = Array.from({ length: 5364 }, () => LETTER);
  const stack = thumbStack(sizes);
  assert.equal(thumbStack(sizes), stack, "the same pages are measured once");
  const pitch = thumbPitch(thumbHeight(LETTER));
  for (const page of [0, 1, 50, 999, 5363]) {
    const seen = stackWindow(stack, page * pitch, 600);
    assert.ok(seen.from <= page && seen.to > page, `page ${page} is drawn`);
    assert.ok(seen.to - seen.from < 12);
    assert.equal(seen.before + (seen.to - seen.from) * pitch + seen.after, sizes.length * pitch);
  }
  assert.deepEqual(stackWindow(stackOf(0, () => 1), 0, 600), { from: 0, to: 0, before: 0, after: 0 });
  assert.equal(stackWindow(stack, 10 ** 9, 600).to, sizes.length);
});

test("the page grid window keeps whole rows and the scroll height", () => {
  const seen = gridWindow(1003, 6, 144, 7200, 400);
  assert.equal(seen.from % 6, 0);
  assert.ok(seen.from <= 300 && seen.to >= 318);
  assert.equal(seen.before + Math.ceil((seen.to - seen.from) / 6) * 144 + seen.after, Math.ceil(1003 / 6) * 144);
  assert.deepEqual(gridWindow(0, 6, 144, 0, 400), { from: 0, to: 0, before: 0, after: 0 });
});

test("spacers stay under the shell's length limit", () => {
  const parts = spacers(400_000);
  assert.ok(parts.every((part) => part <= MAX_SPACER));
  assert.equal(parts.reduce((sum, part) => sum + part, 0), 400_000);
  assert.deepEqual(spacers(0), []);
});

test("the outline marks one entry, the last that starts at or before the page", () => {
  const item = (id: string, page: number | null, children: ReturnType<typeof entry>[] = []) => entry(id, page, children);
  const items = [item("a", 0), item("b", 0, [item("b1", 2), item("b2", 4)]), item("c", 9), item("web", null)];
  assert.equal(currentOutlineId(items, 0), "b");
  assert.equal(currentOutlineId(items, 3), "b1");
  assert.equal(currentOutlineId(items, 30), "c");
  assert.equal(currentOutlineId([item("late", 5)], 1), null);
});

function entry(id: string, page: number | null, children: Array<{ id: string; title: string; page: number | null; url: string | null; children: never[] }>) {
  return { id, title: id, page, url: null, children: children as never[] };
}

test("a deep outline draws only the rows in view", () => {
  const items = Array.from({ length: 40 }, (_, part) => entry(`o.${part}`, part * 100, Array.from({ length: 100 }, (_, at) => entry(`o.${part}.${at}`, part * 100 + at, []) as never)));
  const state = {};
  const rows = outlineRows(items, state);
  assert.equal(rows.length, 4040);
  assert.equal(outlineRows(items, state), rows, "it's laid out once");
  assert.equal(outlineRows(items, { "o.0": false }).length, 3940);
  const seen = gridWindow(rows.length, 1, OUTLINE_ROW, 60_000, 700);
  assert.ok(seen.to - seen.from < 50);
  assert.equal(seen.before + (seen.to - seen.from) * OUTLINE_ROW + seen.after, rows.length * OUTLINE_ROW);
  assert.equal(currentOutlineId(items, 1234), "o.12.34");
});

test("thousands of notes keep one row each at a known height, in page order", () => {
  const note = (page: number, contents: string) => ({ id: `${page}:0`, index: 0, kind: "highlight", page, rects: [], color: "#ffd400", contents, author: "Sam", modified: null, resolved: false, thread: [] });
  const annots = Array.from({ length: 5000 }, (_, at) => note(4999 - at, at % 3 ? "short" : "words ".repeat(400)));
  const { rows, stack } = listedNotes(annots);
  assert.equal(rows.length, 10_000);
  assert.deepEqual([rows[0].page, rows[0].annot, rows[1].annot?.page], [0, null, 0]);
  assert.equal(stack.tops[rows.length], rows.reduce((sum, row) => sum + row.height, 0));
  assert.equal(noteRowHeight(note(0, "words ".repeat(400))), 16 + 3 * 18 + 17);
  const seen = stackWindow(stack, 200_000, 700);
  assert.ok(seen.to - seen.from < 40 && seen.from > 100);
});

test("organize only offers to run when there is something to do", () => {
  const state = initialOrganizeState({ pageCount: 4, docPath: "/a.pdf", docName: "a.pdf" });
  assert.equal(cardsChanged(state.cards, 4), false);
  assert.equal(organizeBlocker(state, 4), "No changes yet");
  assert.equal(organizeBlocker({ ...state, cards: state.cards.slice(1) }, 4), null);
  assert.equal(organizeBlocker({ ...state, cards: state.cards.map((card, at) => (at ? card : { ...card, rotate: 90 })) }, 4), null);
  assert.match(organizeBlocker({ ...state, tab: "merge" }, 4) ?? "", /two PDFs/);
  assert.equal(organizeBlocker({ ...state, tab: "merge", mergePaths: ["/a.pdf", "/b.pdf"] }, 4), null);
  assert.equal(organizeBlocker({ ...state, tab: "split" }, 4), null);
  assert.match(organizeBlocker({ ...state, tab: "split", splitRanges: "9" }, 4) ?? "", /out of range/);
  assert.match(organizeBlocker({ ...state, tab: "extract" }, 4) ?? "", /Select/);
});

test("extract keeps the typed pages and the picked tiles in step", () => {
  assert.equal(toggleExtractPage("", 2, 6), "3");
  assert.equal(toggleExtractPage("1-3", 1, 6), "1, 3");
  assert.equal(toggleExtractPage("2", 1, 6), "");
  assert.deepEqual(extractSelection("5, 1", 6), { pages: [4, 0], error: null });
  assert.match(extractSelection("9", 6).error ?? "", /out of range/);
});

test("files move one place and stop at the ends", () => {
  assert.deepEqual(movePath(["a", "b", "c"], 0, 1), ["b", "a", "c"]);
  assert.deepEqual(movePath(["a", "b", "c"], 0, -1), ["a", "b", "c"]);
  assert.deepEqual(movePath(["a", "b", "c"], 2, 1), ["a", "b", "c"]);
});

test("shortcut labels follow the platform", () => {
  assert.equal(keysLabel("⇧⌘S", true), "⇧⌘S");
  assert.equal(keysLabel("⇧⌘S", false), "Ctrl+Shift+S");
  assert.equal(keysLabel("⌥⌘O", false), "Ctrl+Alt+O");
  assert.equal(keysLabel("⌘−", false), "Ctrl+−");
});

test("page plates fit any page and draw inside it", () => {
  for (const size of [LETTER, { w: 1600, h: 400 }, { w: 0, h: 0 }]) {
    const plate = fitPlate(size);
    assert.ok(plate.w <= 132 && plate.h <= 176);
  }
  const plate = fitPlate(LETTER);
  for (const degrees of [0, 90, -90, 180]) {
    const turned = degrees % 180 ? fitPlate({ w: LETTER.h, h: LETTER.w }) : plate;
    for (const line of textLines(turned, degrees)) {
      for (const x of [line.x1, line.x2] as number[]) assert.ok(x >= 0 && x <= turned.w);
      for (const y of [line.y1, line.y2] as number[]) assert.ok(y >= 0 && y <= turned.h);
    }
  }
  const kept = cropCommands(initialLayoutModalState("crop"), LETTER).at(-1) as { w: number; h: number };
  assert.ok(kept.w > 0 && kept.w < plate.w && kept.h < plate.h);
});

test("the viewer starts with every sheet and popover closed", () => {
  const ui = initialUi();
  assert.equal(ui.sheet, null);
  assert.equal(ui.menu || ui.toolsHub || ui.jump, false);
});

test("note pins read the annotation's own rectangles", () => {
  const source = readFileSync(new URL("../src/components/PageCanvas.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(source, /annot\.rect\b/);
});

test("matching the theme takes the window's own color for the page", () => {
  assert.equal(pageOn("#40363aff", true), "#33252b");
  assert.equal(pageOn("#f4e6e9ff", false), "#faf4f5");
  assert.equal(pageOn(null, true), null);
  assert.equal(pageOn("inherit", true), null);
  assert.equal(paperStyle("theme", true, "#33252b").pageHex, "#33252b");
  assert.equal(paperStyle("sepia", true, "#33252b").pageHex, paperStyle("sepia", true).pageHex);
});

test("only one place decides how the pane is rounded, since newer hosts clip it themselves", () => {
  const files = readdirSync(new URL("../src/", import.meta.url), { recursive: true, encoding: "utf8" }).filter((file) => /\.tsx$/.test(file)).map((file) => file.replaceAll("\\", "/"));
  const rounded = files.filter((file) => readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8").includes("rounded-[11px]"));
  assert.deepEqual(rounded, ["ui/Surface.tsx"]);
});

test("dark paper shows ink the way the page will be drawn", () => {
  assert.equal(inkOnPaper("#000000", false), "#000000");
  assert.equal(inkOnPaper("#000000", true), "#d8d8da");
  assert.equal(inkOnPaper("#ffffff", true), paperStyle("theme", true).pageHex);
  assert.equal(inkOnPaper("#2563eb", true), "#2563eb");
  assert.equal(paperIsDark("theme", true), true);
  assert.equal(paperIsDark("light", true), false);
  assert.equal(paperIsDark("dark", false), true);
});

test("a hidden copy tells Read a page's height, and a frame before layout doesn't", () => {
  assert.equal(measuredHeight(MEASURE_TAIL + 900), 900);
  assert.equal(measuredHeight(700), null);
  assert.equal(measuredHeight(Number.NaN), null);
});

test("the plugin and its engine report one version", () => {
  const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
  const version = JSON.parse(read("plugin.json")).version;
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(/^version = "(.+)"$/m.exec(read("engine/daemon/Cargo.toml"))?.[1], version);
  assert.equal(/name = "ardia-darkline"\nversion = "(.+)"/.exec(read("engine/Cargo.lock"))?.[1], version);
  assert.match(read("engine/daemon/src/main.rs"), /VERSION: &str = env!\("CARGO_PKG_VERSION"\)/);
});

test("the plugin uses only what the plugin runtime provides", () => {
  const root = new URL("../src/", import.meta.url);
  const files = readdirSync(root, { recursive: true }).map(String).filter((name) => /\.tsx?$/.test(name));
  assert.ok(files.length > 20);
  const missing = /(?<![\w.$"'`/])(?:TextEncoder|TextDecoder|URL|URLSearchParams|Buffer|structuredClone|fetch|atob|btoa|Intl|crypto|localStorage|navigator|globalThis\.process)\s*[.(]/;
  for (const name of files) assert.doesNotMatch(readFileSync(new URL(name, root), "utf8"), missing, name);
});

const sourceOf = (path: string) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");

test("controls sit on a solid plate where the host's glass can't hold them", () => {
  const source = sourceOf("ui/Surface.tsx");
  assert.match(source, /acceptsChildren === true/);
  assert.match(source, /if \(!glassShown\(\)\) return <div class=\{`relative bg-surface /);
});

test("every view is built from the shared components", () => {
  const banned: Array<[RegExp, string]> = [
    [/\bLiquidGlass\b/, "glass comes from Surface"],
    [/<TextInput\b/, "fields come from Field"],
    [/<Animated\b(?! (?:key="bar"|x=\{margin))/, "things that come and go use Presence"],
    [/<(?:div|img)\b[^>]*\bonClick=/s, "anything pressable is a Press or a button"],
    [/\bactive:(?:bg|text|border)/, "pressed looks belong to Press"],
    [/shadow-(?:xl|2xl)\b(?!">)/, "floating things use a Surface"],
    [/w-px h-4/, "dividers use Divider"],
  ];
  const views = readdirSync(new URL("../src/components/", import.meta.url)).map((name) => `components/${name}`);
  for (const view of [...views, "viewer.tsx"]) {
    const source = sourceOf(view);
    for (const [pattern, why] of banned) assert.doesNotMatch(source, pattern, `${view}: ${why}`);
  }
});

test("the Read selection bar never sits on the text beside or below the words", () => {
  const place = (width: number, y: number, scroll: number) => readPill({ x: 100, y, width: 120, height: 24 }, { width, height: 700 }, scroll, 360, 130);
  const column = readColumn(1180);
  const wide = place(1180, 200, 0);
  assert.equal(wide?.stacked, true);
  assert.ok(wide.x >= (1180 - column) / 2 + column && wide.x + STACK_WIDTH <= 1180, "a wide window puts it in the margin");
  const top = READ_INSET + READ_TOP + 200;
  assert.deepEqual([place(700, 200, 0)?.y, place(700, 200, 0)?.stacked], [top - 44, false]);
  assert.equal(place(700, 10, 0)?.y, READ_INSET + READ_TOP + 10 + 32, "under the toolbar it goes below the words");
  for (const width of [420, 700, 1180]) for (const scroll of [0, 180, 900]) {
    const at = place(width, 500, scroll);
    if (at) assert.ok(at.y >= READ_INSET && at.y + 36 <= 700 && at.x >= 8, `${width} ${scroll}`);
  }
  assert.equal(place(1180, 200, 4000), null, "it leaves with its words");
});

function reader(count: number, whole = false) {
  const real = (page: number) => 300 + ((page * 977) % 2400);
  const heights = new Map<number, number>();
  const pages: RunPages = { count, has: () => true, known: (page) => heights.get(page) ?? null, guess: (page) => real(page) * (page % 2 ? 0.8 : 1.3) };
  let run: Run = startRun(0);
  let top = 0;
  const at = (page: number) => {
    let y = run.y;
    for (let p = run.first; p < page; p++) y += real(p);
    return y - top;
  };
  const settle = () => {
    for (let round = 0; round < 400; round++) {
      const before = run;
      const wanted = unmeasured(run, pages, whole, 2);
      for (const page of wanted) heights.set(page, real(page));
      const next = advanceRun(run, { top, height: 760 }, pages, whole);
      run = next.run;
      top += next.shift;
      if (!wanted.length && before.first === run.first && before.end === run.end && !next.shift) return;
    }
    assert.fail("Read never settles");
  };
  return {
    pages,
    at,
    get run() { return run; },
    get top() { return top; },
    open(page: number) { run = startRun(page); top = Math.max(0, run.y - 12); settle(); },
    scroll(by: number) { top = Math.max(0, top + by); settle(); },
  };
}

test("Read keeps a few pages mounted however long the document is, and never moves what's on screen", () => {
  const read = reader(5364);
  read.open(2600);
  assert.equal(Math.round(read.at(2600)), 12, "it opens at the page");
  for (const step of [90, -90, 700, -700]) {
    for (let i = 0; i < 300; i++) {
      const page = runPageAt(read.run, read.pages, read.top);
      const before = read.at(page);
      read.scroll(step);
      assert.ok(read.run.end - read.run.first <= 12, `${read.run.end - read.run.first} pages mounted`);
      assert.ok(read.run.y >= 0 && read.run.y <= RUNWAY, `${read.run.y}`);
      if (page >= read.run.first && page < read.run.end) assert.ok(Math.abs(read.at(page) - (before - step)) < 1e-6, `page ${page} moved by itself`);
      const covered = read.run.y <= read.top || read.run.first === 0;
      assert.ok(covered && runBottom(read.run, read.pages) >= read.top + 700, "the view is never empty");
    }
  }
});

test("Read reaches both ends, and the first page starts at the top", () => {
  const read = reader(30);
  read.open(12);
  for (let i = 0; i < 400 && (read.top > 0 || read.run.first > 0); i++) read.scroll(-300);
  assert.deepEqual([read.run.first, read.run.y, read.top], [0, 0, 0]);
  for (let i = 0; i < 400 && read.run.end < 30; i++) read.scroll(400);
  assert.equal(read.run.end, 30);
  const short = reader(20, true);
  short.open(9);
  assert.deepEqual([short.run.first, short.run.end, short.run.y], [0, 20, 0], "a short document is mounted whole, so Select All takes all of it");
  assert.ok(Math.abs(short.at(9) - 12) < 1e-6);
});

test("with every height known, only the pages around the view are mounted, where they belong", () => {
  const tops = [0];
  for (let page = 0; page < 40; page++) tops.push(tops[page] + 300 + ((page * 977) % 1900));
  const total = tops[40];
  for (let top = 0; top < total; top += 131) {
    const run = exactRun(tops, { top, height: 700 });
    assert.equal(run.y, tops[run.first]);
    assert.ok(run.first === 0 || tops[run.first] <= top - RUN_AHEAD + 1e-6 || tops[run.first + 1] > top - RUN_AHEAD);
    assert.ok(run.end === 40 || tops[run.end] >= top + 700 + RUN_AHEAD, "the view and what's just below it are covered");
    assert.ok(run.end > run.first && tops[run.end - 1] < top + 700 + RUN_AHEAD, "and nothing further");
  }
  assert.deepEqual(exactRun([0, 500], { top: 90_000, height: 700 }), { first: 0, end: 1, y: 0 });
});

test("a page's guessed height grows with its words", () => {
  const block = (words: number) => ({ kind: "paragraph", text: "word ".repeat(words), level: 0, page: 1 });
  const at = (words: number) => estimatePage(null, [block(words)], 17, 10, 660);
  assert.ok(at(400) > at(40) && at(40) > at(4));
  assert.ok(estimatePage("A title", [], 17, 10, 660) > 60);
});

test("equations are set at the text's size and never wider than the column", () => {
  const at = (w: number, number: string | null) => pictureSize({ kind: "formula", text: "", level: 0, page: 0, number, rect: { x: 0, y: 0, w, h: 30 } }, 17, 9, 660);
  assert.equal(at(100, null).w, Math.round((100 * 17) / 9));
  assert.ok(at(500, "(18)").w <= 660 - 52);
  assert.ok(Math.abs(at(500, "(18)").w / at(500, "(18)").h - 500 / 30) < 0.3);
});

test("the plates follow the Liquid Glass setting while the viewer is open, where the system can draw it", async () => {
  const plist = (version: string) => `<dict><key>ProductVersion</key>\n<string>${version}</string></dict>`;
  assert.deepEqual([plist("26.1"), plist("27"), plist("15.6"), "", null].map(drawsGlass), [true, true, false, false, false]);
  let style = "glass";
  let clock = 0;
  let asked = 0;
  let drawn = 0;
  const watch = (system: string) => new GlassWatch({ style: async () => (asked++, style), system: async () => plist(system), now: () => clock, changed: () => drawn++ });
  const old = watch("15.6");
  await old.look();
  assert.deepEqual([glassShown(), asked, drawn], [false, 0, 0], "an older system keeps the solid plates and is never asked");
  const live = watch("27.2");
  await live.look();
  assert.deepEqual([glassShown(), drawn], [true, 1]);
  style = "classic";
  await live.look();
  assert.deepEqual([glassShown(), asked], [true, 1], "drawing again at once doesn't ask again");
  clock = 1300;
  await live.look();
  assert.deepEqual([glassShown(), drawn], [false, 2], "turning it off in Settings turns the plates solid");
});
