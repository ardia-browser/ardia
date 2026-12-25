import { test } from "node:test";
import assert from "node:assert/strict";
import { openStage } from "./stage/open.ts";
import type { Stage } from "./stage/open.ts";

const { BarDock, THROW_SPEED, flownTo, landingEdge, restY, throwPace } = await import("../src/dock.ts");
const { mergePrefs } = await import("../src/store.ts");
const { dragPress } = await import("../src/press.ts");
const { BAR } = await import("../src/ui/tokens.ts");

const HEIGHT = 760;
const FOOT = HEIGHT - BAR.height - BAR.top;

test("a throw goes the way it was thrown, and a slow release goes to the nearer edge", () => {
  const middle = (BAR.top + FOOT) / 2;
  assert.equal(landingEdge(BAR.top + 40, THROW_SPEED, HEIGHT), "bottom");
  assert.equal(landingEdge(BAR.top + 40, THROW_SPEED - 1, HEIGHT), "top");
  assert.equal(landingEdge(FOOT - 40, -THROW_SPEED, HEIGHT), "top");
  assert.equal(landingEdge(FOOT - 40, 1 - THROW_SPEED, HEIGHT), "bottom");
  assert.equal(landingEdge(middle - 1, 0, HEIGHT), "top");
  assert.equal(landingEdge(middle + 1, 0, HEIGHT), "bottom");
});

const seen = (dock: InstanceType<typeof BarDock>, edge: "top" | "bottom", now: number) => {
  const { y, shift } = dock.place(edge, HEIGHT, now);
  return y + shift;
};

test("the bar follows the pointer exactly, gives a little past each edge, and lands without overshooting", () => {
  const dock = new BarDock("top");
  dock.place("top", HEIGHT, 0);
  dock.press(BAR.top + 10, 0);
  assert.equal(dock.move(BAR.top + 13, 8), null, "a shaky click isn't a drag");
  assert.equal(dock.move(BAR.top + 110, 16), "started");
  assert.equal(seen(dock, "top", 16), BAR.top + 100);
  dock.move(BAR.top - 30, 24);
  assert.equal(seen(dock, "top", 24), BAR.top - 10);
  dock.move(BAR.top + 60, 32);
  dock.move(BAR.top + 90, 48);
  assert.equal(dock.release(50), "bottom");
  const { y, shift, motion, flying } = dock.place("bottom", HEIGHT, 50);
  assert.deepEqual([y + shift, flying, motion.easing], [FOOT, true, "spring"]);
  assert.ok("damping" in motion && Math.abs(motion.damping - 2 * Math.sqrt(motion.stiffness)) < 1e-6);
  let last = 0;
  for (let at = 0; at <= 700; at += 16) {
    const now = flownTo({ from: 80, to: FOOT, at: 0, pace: throwPace(1500, FOOT - 80) }, at);
    assert.ok(now >= last && now <= FOOT, `${now} at ${at}`);
    last = now;
  }
  assert.ok(FOOT - last < 1);
});

test("a flying bar can be caught where it is, and a pause before letting go is no throw", () => {
  const dock = new BarDock("top");
  dock.place("top", HEIGHT, 0);
  dock.place("bottom", HEIGHT, 1000);
  const half = flownTo({ from: BAR.top, to: FOOT, at: 1000, pace: 20 }, 1080);
  assert.ok(half > BAR.top + 50 && half < FOOT - 50);
  dock.press(half + 20, 1080);
  assert.equal(dock.move(half + 28, 1090), "started");
  assert.ok(Math.abs(seen(dock, "bottom", 1090) - (half + 8)) < 1e-6);
  dock.move(BAR.top + 60, 1100);
  assert.equal(dock.release(1300), "top");
  dock.press(FOOT + 5, 3000);
  dock.move(FOOT + 60, 3010);
  assert.equal(dock.release(3010), null, "a press beside the bar moves nothing");
});

test("the place is kept, and anything unknown means the top", () => {
  assert.equal(mergePrefs({ toolbarPosition: "bottom" }).toolbarPosition, "bottom");
  for (const raw of [null, {}, { toolbarPosition: "left" }]) assert.equal(mergePrefs(raw).toolbarPosition, "top");
});

const holder = (stage: Stage, key: string) => stage.nodes().find(({ node }) => node.key === key);
const height = (stage: Stage, key: string) => stage.nodes().find(({ node }) => node.key === key && typeof node.props.y === "number")?.node.props.y;
const classes = (stage: Stage, key: string) => holder(stage, key)?.path.map((node) => String(node.props.class ?? "")).join(" ") ?? "";

test("at the bottom everything the toolbar opens goes up, and the page gets the room at the top back", async () => {
  const saved: unknown[] = [];
  const stage = await openStage({ width: 720 });
  const { doc } = stage;
  Object.assign(doc.registry.services, { writePref: async (_: string, value: unknown) => void saved.push(value) });
  assert.equal(await doc.run("pdf-viewer.moveToolbar"), true);
  for (let turn = 0; turn < 4; turn++) await stage.sync();
  assert.equal((saved.at(-1) as { toolbarPosition: string }).toolbarPosition, "bottom");
  assert.deepEqual([doc.inset, doc.foot, doc.scroll.y], [0, 60, 0]);
  assert.equal(height(stage, "toolbar"), FOOT);
  for (const [name, button] of [["drop-menu", "menu"], ["drop-tools", "tools"]]) {
    await stage.press(button);
    assert.ok(stage.has(`${name}-up`), name);
    assert.ok(!stage.has(name), name);
    assert.match(classes(stage, `${name}-up`), /bottom-\[46px\]/);
    await stage.press(button);
  }
  await stage.press("find");
  assert.equal(height(stage, "find-host"), FOOT - BAR.drop);
  doc.scrollTo({ x: 0, y: 1e6 });
  assert.equal(doc.scroll.y + doc.viewport.height, doc.layout().height + 60, "the last page can clear the bar");
  await stage.press("menu");
  await stage.press("menu-toolbar-top");
  assert.ok(stage.has("drop-menu"));
  assert.equal(doc.toolbarEdge, "top");
  assert.equal(doc.inset, 60);
});

test("dragging the bar by a button never presses it", async () => {
  const stage = await openStage({});
  await stage.press("tool-highlight", dragPress);
  assert.equal(stage.doc.tool, "select");
  await stage.press("tool-highlight");
  assert.equal(stage.doc.tool, "highlight", "a press right after a drag is its own");
});

test("dragging the bar by its plus never zooms", async () => {
  const stage = await openStage({});
  const { zoom } = stage.doc.layout();
  await stage.press("zoom-in", dragPress);
  assert.equal(stage.doc.layout().zoom, zoom);
});

test("with less motion the bar can be dragged again the moment it lands", () => {
  const dock = new BarDock("top");
  dock.place("top", HEIGHT, 0, true);
  assert.equal(dock.place("bottom", HEIGHT, 1000, true).flying, false);
  dock.press(FOOT + 10, 1100);
  assert.equal(dock.move(FOOT - 40, 1110), "started");
});

test("at the bottom, a second bar never covers the end of the last page, and the color wheel opens inside the window", async () => {
  const stage = await openStage({ width: 720, bars: "two" });
  const { doc } = stage;
  await doc.run("pdf-viewer.moveToolbar");
  for (let turn = 0; turn < 4; turn++) await stage.sync();
  doc.setTool("marker");
  assert.equal(doc.foot, 60 + BAR.drop);
  doc.scrollTo({ x: 0, y: 1e6 });
  assert.equal(doc.scroll.y + doc.viewport.height, doc.layout().height + 60 + BAR.drop);
  await stage.sync();
  await stage.press("draw-style");
  doc.togglePicker("mark");
  await stage.sync();
  assert.ok(stage.has("panel-picker-up") && !stage.has("panel-picker"));
  assert.match(classes(stage, "panel-picker-up"), /bottom-0/);
});
