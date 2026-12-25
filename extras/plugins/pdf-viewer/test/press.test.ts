import { test } from "node:test";
import assert from "node:assert/strict";
import { asked } from "./stage/host.ts";
import { openStage } from "./stage/open.ts";
import type { Options, Placed, Stage } from "./stage/open.ts";
import { cx, isNode } from "./stage/shell.ts";

const { Presence, angleAt, settleMotion } = await import("../src/ui/motion.tsx");
const { DRAW_TOOLS } = await import("../src/draw.ts");
const { NEAR_GAP, NEAR_MS, afterPress, drawsHeldFor, freeDraws, holdDraws, overControls } = await import("../src/press.ts");

const { BAR } = await import("../src/ui/tokens.ts");
const { READ_PAD, readColumn } = await import("../src/read.ts");

type Scene = { name: string; options?: Options; open?: (stage: Stage) => Promise<void> };

const press = (...keys: string[]) => async (stage: Stage) => {
  for (const key of keys) await stage.press(key);
};
const read = async (stage: Stage) => {
  await stage.doc.setMode("read");
  await stage.sync();
};
const select = async (stage: Stage) => {
  stage.doc.selection = { page: 0, text: "Tiles", markdown: "Tiles", rects: [{ x: 72, y: 300, w: 200, h: 14 }] } as never;
  await stage.sync();
};
const mark = async (stage: Stage) => {
  stage.doc.selectMark("0:0");
  await stage.sync();
};
const tab = (name: string) => async (stage: Stage) => {
  if (!stage.doc.sidebarOpen) stage.doc.toggleSidebar();
  stage.doc.setSidebarTab(name as never);
  await stage.sync();
};
const query = async (stage: Stage) => {
  await stage.press("find");
  stage.doc.find = { ...stage.doc.find, query: "tiles", done: true, active: 0, matches: [0, 1].map((page) => ({ page, rects: [{ x: 72, y: 120, w: 30, h: 13 }] })) } as never;
  await stage.sync();
};

const SCENES: Scene[] = [
  ...[1100, 720, 640, 520, 400].flatMap((width): Scene[] => [
    { name: `Page bar at ${width}`, options: { width, dirty: true } },
    { name: `Read bar at ${width}`, options: { width, dirty: true }, open: read },
    { name: `Draw bar at ${width}`, options: { width, dirty: true }, open: press("tool-ink", "draw-rect") },
    { name: `Draw bar with nothing picked at ${width}`, options: { width, dirty: true }, open: press("tool-ink") },
    { name: `Highlight bar at ${width}`, options: { width, dirty: true }, open: press("tool-highlight") },
    { name: `Both bars, drawing, at ${width}`, options: { width, bars: "two", dirty: true }, open: press("tool-ink", "draw-ellipse") },
    { name: `Both bars, highlighting, at ${width}`, options: { width, bars: "two", dirty: true }, open: press("tool-highlight") },
    { name: `More menu at ${width}`, options: { width, dirty: true }, open: press("menu") },
  ]),
  { name: "Style panel", options: { width: 720 }, open: press("tool-ink", "draw-rect", "draw-style") },
  { name: "Text style panel", options: { width: 720 }, open: press("tool-ink", "draw-text", "draw-style") },
  { name: "Highlight color wheel", open: press("tool-highlight", "mark-wheel") },
  { name: "More menu in Read", open: async (stage) => { await read(stage); await stage.press("menu"); } },
  { name: "Tools", open: press("tools") },
  { name: "Find bar", open: query },
  { name: "Selection bar", open: select },
  { name: "Selected highlight", open: mark },
  { name: "Sidebar pages", open: tab("pages") },
  { name: "Sidebar outline", open: tab("outline") },
  { name: "Sidebar notes", open: tab("notes") },
  { name: "Sidebar layers", open: tab("layers") },
  { name: "Sidebar info", open: tab("info") },
];

const UNSEEN = new Set(["version", "drawnReadTop", "suppressCanvasUntil", "flushHandle", "asks"]);
const PILLS = new Set(["main-active", "draw-active", "mark-active", "popover-backdrop"]);

function faceOf(value: unknown, pressed: string): unknown {
  if (Array.isArray(value)) return value.map((child) => faceOf(child, pressed));
  if (!isNode(value)) return value ?? null;
  if (value.key === pressed || PILLS.has(value.key ?? "")) return value.key;
  const props = Object.fromEntries(Object.entries(value.props).filter(([name, prop]) => name !== "children" && typeof prop !== "function"));
  return [value.type, value.key, props, faceOf(value.props.children, pressed)];
}

function seen(stage: Stage, pressed: string): string {
  const state = Object.entries(stage.doc).filter(([name, value]) => !UNSEEN.has(name) && (value === null || typeof value !== "object") && typeof value !== "function");
  return JSON.stringify([faceOf(stage.tree(), pressed), state, stage.doc.target, stage.calls.length, asked.length]);
}

function pressable({ node }: Placed): boolean {
  return typeof node.props.onClick === "function";
}

function disabled({ node }: Placed): boolean {
  return String(node.props.class).includes("cursor-default");
}

function alreadySo(stage: Stage, key: string): boolean {
  const { doc } = stage;
  const now = [`mode-${doc.mode}`, `mark-${doc.tool}`, `draw-${doc.tool}`, `mark-${doc.color}`, `paper-${doc.readPaper}`, `menu-paper-${doc.mode === "read" ? doc.readPaper : doc.paper}`, `menu-rows-${doc.perRow}`, `sidebar-tabs-${doc.sidebarTab}`, `thumb-${doc.page}`];
  const style = doc.drawStyle();
  return [...now, `style-stroke-${style.stroke}`, `style-fill-${style.fill || "none"}`, `style-width-${style.width}`, `style-line-${style.line}`, `style-edges-${style.edges}`, `style-size-${doc.textSize}`, `picker-${doc.color}`, `annot-color-${doc.selectedAnnot?.color}`].includes(key);
}

async function open(scene: Scene): Promise<Stage> {
  const stage = await openStage(scene.options);
  await scene.open?.(stage);
  return stage;
}

for (const scene of SCENES) {
  test(`every button does something: ${scene.name}`, async () => {
    const first = await open(scene);
    const keys = first.nodes().filter((placed) => pressable(placed) && !disabled(placed)).map(({ node }) => String(node.key));
    assert.ok(keys.length > 0);
    const dead: string[] = [];
    for (const key of keys) {
      const stage = await open(scene);
      if (alreadySo(stage, key)) continue;
      const before = seen(stage, key);
      await stage.press(key);
      if (seen(stage, key) === before) dead.push(key);
    }
    assert.deepEqual(dead, []);
  });
}

test("a press keeps its place in the tree, so a redraw in the middle can't lose it", async () => {
  for (const scene of SCENES) {
    const stage = await open(scene);
    const taken = new Set<string>();
    for (const { node, path } of stage.nodes().filter(pressable)) {
      const holders = [...path, node].filter(({ props }) => typeof props.onClick === "function" || typeof props.onHover === "function" || /\b(?:hover|active):/.test(String(props.class)));
      assert.ok(holders.every(({ key }) => key), `${scene.name}: ${node.key} or something around it has no key`);
      const place = holders.map(({ key }) => key).join("/");
      assert.ok(!taken.has(place), `${scene.name}: two buttons are called ${place}`);
      taken.add(place);
    }
  }
});

test("a press on anything the toolbar opens never reaches what's behind it", async () => {
  const opens: Array<[string[], string, Options]> = [
    [["menu"], "menu-print", {}],
    [["tools"], "hub-tool-merge", {}],
    [["tool-highlight", "mark-wheel"], "wheel", {}],
    [["tool-ink", "draw-style"], "style-width-4", { width: 640 }],
    [["tool-ink"], "draw-rect", { bars: "two" }],
  ];
  for (const [keys, inside, options] of opens) {
    const stage = await openStage(options);
    for (const key of keys) await stage.press(key);
    const { path } = stage.nodes().find(({ node }) => node.key === inside) ?? assert.fail(inside);
    const drop = path.findLastIndex(({ key }) => /^drop-/.test(key ?? ""));
    assert.ok(path.slice(drop + 1).some(({ props }) => typeof props.onMouseDown === "function"), `${inside} hangs outside the bar, so it needs a guard of its own`);
  }
});

test("Style opens a panel whatever tool is picked, and closes again", async () => {
  for (const width of [720, 640, 520]) {
    for (const tool of DRAW_TOOLS.filter((name) => name !== "image")) {
      const stage = await openStage({ width });
      await stage.press("tool-ink");
      if (!stage.has(`draw-${tool}`)) continue;
      if (tool !== "select") await stage.press(`draw-${tool}`);
      const bar = stage.has("draw-style");
      assert.ok(bar, `${tool} at ${width}`);
      await stage.press("draw-style");
      assert.ok(stage.has(tool === "marker" ? "style-marker" : "style-stroke"), `${tool} at ${width}`);
      await stage.press("draw-style");
      assert.ok(!stage.has("style-stroke") && !stage.has("style-marker"), `${tool} at ${width}`);
    }
  }
});

test("a style picked with no shape tool is worn by the next shape", async () => {
  const stage = await openStage({ width: 640 });
  for (const key of ["tool-ink", "draw-style", "style-width-4", "style-line-dashed"]) await stage.press(key);
  await stage.press("draw-rect");
  assert.deepEqual([stage.doc.drawStyle().width, stage.doc.drawStyle().line], [4, "dashed"]);
});

test("the markup bar takes the main bar's place, and Back returns it", async () => {
  const stage = await openStage();
  await stage.press("tool-ink");
  assert.deepEqual([stage.has("draw-rect"), stage.has("sidebar")], [true, false]);
  await stage.press("bars");
  assert.deepEqual([stage.has("draw-rect"), stage.has("sidebar")], [true, true]);
  await stage.press("bars");
  await stage.press("back");
  assert.deepEqual([stage.has("draw-rect"), stage.has("sidebar"), stage.doc.sketching], [false, true, false]);
});

test("what closes stays drawn while it fades, but its buttons no longer answer", async () => {
  const stage = await openStage();
  await stage.press("menu");
  const row = stage.nodes().find(({ node }) => node.key === "menu-print");
  assert.ok(row);
  const menu = stage.nodes().find(({ node }) => node.key === "menu");
  (menu?.node.props.onClick as (event: unknown) => void)({});
  stage.draw();
  assert.ok(stage.has("menu-print"));
  const before = stage.calls.length;
  (row.node.props.onClick as (event: unknown) => void)({});
  assert.equal(stage.calls.length, before);
  settleMotion(cx);
  stage.draw();
  assert.ok(!stage.has("menu-print"));
});

test("something that opens again while it's closing is kept", () => {
  const drawn = (open: boolean, text: string) => (Presence({ id: "again", open, children: text }, cx as never) as { props: Record<string, unknown> }).props;
  assert.deepEqual([drawn(true, "a").children, drawn(false, "").children, drawn(false, "").opacity], ["a", "a", 0]);
  assert.deepEqual([drawn(true, "b").children, drawn(true, "b").opacity], ["b", 1]);
  settleMotion(cx);
  assert.equal(drawn(true, "b").children, "b");
});

test("the page waits for a press to finish before it redraws", () => {
  let drawn = 0;
  holdDraws();
  assert.ok(drawsHeldFor() > 0);
  afterPress(() => drawn++);
  assert.equal(drawn, 0);
  freeDraws();
  assert.deepEqual([drawn, drawsHeldFor()], [1, 0]);
});

test("with the pointer on a bar the page redraws less often, but never stops", () => {
  overControls(1000);
  assert.equal(drawsHeldFor(990, 1000), NEAR_GAP - 10);
  assert.equal(drawsHeldFor(1000 - NEAR_GAP, 1000), 0);
  assert.equal(drawsHeldFor(1000 + NEAR_MS, 1001 + NEAR_MS), 0, "and as usual once the pointer has been still or gone for a moment");
});

test("the second row unfolds as its own movement, and the arrow turns over with it", async () => {
  const stage = await openStage();
  await stage.press("tool-ink");
  const fold = () => stage.nodes().find(({ node }) => node.key === "drop-sub-fold")?.node.props as Record<string, number>;
  const arrow = () => (stage.nodes().find(({ node, path }) => node.type === "Canvas" && path.some(({ key }) => key === "bars"))?.node.props.commands as Array<{ points: number[][] }>)[0].points[1][1];
  const [shut, down] = [fold().height, arrow()];
  await stage.press("bars");
  assert.deepEqual([shut, fold().height > 60], [0, true]);
  assert.ok(arrow() < down, "it points up once the row is open");
  const row = stage.nodes().find(({ node }) => node.key === "drop-sub")?.node.props;
  assert.deepEqual([row?.opacity, Number(row?.y) >= 0], [1, true]);
  await stage.press("bars");
  assert.deepEqual([fold().height, arrow()], [0, down]);
});

test("the arrow turns smoothly from wherever it is", () => {
  const turn = { from: 0, to: 180, at: 1000 };
  const angles = [0, 60, 120, 180, 240, 400].map((after) => angleAt(turn, 1000 + after));
  assert.deepEqual([angles[0], angles[4], angles[5]], [0, 180, 180]);
  for (let at = 1; at < 5; at++) assert.ok(angles[at] > angles[at - 1] && angles[at] <= 180, "no bounce");
});

test("buttons in a bar are circles with the same room on every side of the capsule", async () => {
  for (const scene of SCENES.slice(0, 7)) {
    const stage = await open(scene);
    for (const { node, path } of stage.nodes().filter(pressable)) {
      const inBar = path.some(({ key }) => key === "bar" || key === "drop-sub");
      if (inBar) assert.match(String(node.props.class), /rounded-full/, `${scene.name}: ${node.key}`);
    }
  }
  assert.equal(BAR.height / 2 - BAR.pad, BAR.button / 2, "so their corners share one center");
});

test("nothing on screen overshoots", async () => {
  const { MOTION } = await import("../src/ui/tokens.ts");
  for (const [name, motion] of Object.entries(MOTION)) if (motion.easing === "spring") assert.ok(motion.damping >= 2 * Math.sqrt(motion.stiffness), name);
});

test("the wheel stays with whatever floats over the page, and passes through what sits in it", async () => {
  const contains = ({ node, path }: Placed) => [node, ...path].some((at) => / ?overscroll-contain\b/.test(String(at.props.class ?? "")));
  const holds = (stage: Stage, key: string) => {
    const placed = stage.nodes().find(({ node }) => node.key === key);
    assert.ok(placed, `${key} is on screen`);
    return contains(placed);
  };
  const stage = await openStage({});
  stage.doc.toggleSidebar();
  await stage.sync();
  assert.ok(holds(stage, "sidebar-pages"));
  assert.ok(!holds(stage, "page-scroll"));
  assert.ok(!holds(stage, "find"), "the toolbar lets the page scroll");
  await stage.press("menu");
  assert.ok(holds(stage, "menu-print"));
  assert.ok(holds(stage, "popover-backdrop"));
  await stage.press("menu-shortcuts");
  assert.ok(holds(stage, "shortcuts-body") && holds(stage, "shortcuts-close"));
  const tools = await openStage({});
  await tools.press("tools");
  assert.ok(holds(tools, "hub-tool-merge"));
  await tools.press("hub-tool-organize");
  assert.ok(holds(tools, "organize-blank"));
});

test("on an app that scrolls everything under the pointer, the page holds still behind a panel", async () => {
  const stage = await openStage({});
  const page = () => stage.nodes().find(({ node }) => node.key === "page-scroll")?.node.props.direction;
  const hover = async (hovered: boolean) => {
    const pages = stage.nodes().find(({ node }) => node.key === "sidebar-pages");
    const side = [...(pages?.path ?? [])].reverse().find((node) => typeof node.props.onHover === "function");
    (side?.props.onHover as (event: unknown) => void)({ hovered });
    await stage.sync();
  };
  assert.equal(page(), "both");
  await stage.press("menu");
  assert.equal(page(), "horizontal");
  await stage.press("menu-shortcuts");
  assert.equal(page(), "horizontal");
  await stage.press("shortcuts-close");
  assert.equal(page(), "both");
  await stage.press("sidebar");
  assert.equal(page(), "both", "an open sidebar alone holds nothing");
  await hover(true);
  assert.equal(page(), "horizontal");
  await hover(false);
  assert.equal(page(), "both");
  await hover(true);
  await stage.press("sidebar");
  assert.equal(page(), "both", "closing the sidebar under the pointer lets go");
  await stage.press("menu");
  stage.doc.setZoom(4);
  await stage.sync();
  assert.equal(page(), "both", "a page wider than the window would move sideways instead");
});

test("nothing behind the viewer ever shows through it", async () => {
  for (const dark of [false, true]) {
    const stage = await openStage({ dark });
    for (const mode of ["page", "read"] as const) {
      await stage.doc.setMode(mode);
      const root = stage.draw();
      assert.ok(isNode(root));
      assert.match(String(root.props.class), /bg-\[#[0-9a-f]{6}\]/, `${mode} ${dark}`);
    }
  }
});

test("opening anything over the sidebar never moves, restyles or covers what is behind it", async () => {
  for (const width of [720, 1018, 1100, 1600]) {
    for (const mode of ["page", "read"] as const) {
      const stage = await openStage({ width });
      const { doc } = stage;
      if (mode === "read") await doc.setMode("read");
      doc.toggleSidebar();
      await stage.sync();
      const behind = () => {
        const host = stage.nodes().find(({ node }) => node.key === "sidebar-host")!;
        const column = stage.nodes().find(({ node }) => node.key === "read-column");
        return JSON.stringify([host.node.props, column?.node.props ?? null, doc.layout().zoom, doc.scroll, doc.side, doc.beside]);
      };
      const before = behind();
      for (const button of ["tools", "menu", "counter"]) {
        await stage.press(button);
        assert.equal(behind(), before, `${button} at ${width} in ${mode}`);
        assert.ok(stage.has("sidebar"), `${button} at ${width} in ${mode}`);
        await stage.press(button === "counter" ? "tools" : button);
        if (button === "counter") await stage.press("tools");
        assert.equal(behind(), before, `after ${button} at ${width} in ${mode}`);
      }
      if (mode === "read") assert.ok(doc.side > 0 && doc.side + readColumn(doc.beside) + 2 * READ_PAD <= width, "the whole column is beside it");
    }
  }
});
