import assert from "node:assert/strict";
import { after, before, test } from "node:test";
const { useBrowser } = await import("../browser/store.ts");
const model = await import("../browser/model.ts");
const held = await import("./heldTabPress.ts");
const { devTabPresses } = await import("../telemetry/tabPresses.ts");
const client = await import("../telemetry/client.ts");

const S = () => useBrowser.getState();
const realNow = performance.now.bind(performance);
let clock = 1_000_000;
before(() => {
  performance.now = () => clock;
  client.setSharing(true, "settings");
});
after(() => {
  performance.now = realNow;
  client.setSharing(false, "settings");
});

const CLOSE = { x: 220, y: 40 };
let start = 90_000;
const event = (point = CLOSE, mods = {}) => ({ nativeEvent: { identifier: "0", pageX: point?.x, pageY: point?.y, ...mods }, touchHistory: { touchBank: [{ startTimeStamp: ++start }] } });

function rows(count = 5) {
  S().hydrate({});
  const w = S().createWindow({ url: "https://shown.com/" });
  const [shown] = S().windows[w].tabIds;
  const ids = Array.from({ length: count }, (_, i) => S().newTab(w, { url: `https://row${i}.com/`, background: true }));
  return { w, shown, ids };
}

function closeButton(tabId, { gapMs = 150, point = CLOSE } = {}) {
  clock += gapMs;
  held.pressRowClose(tabId, event(point));
}

function rowClick(w, tabId, { gapMs = 150, point = CLOSE, mods = {}, onDoubleClick, row = true } = {}) {
  clock += gapMs;
  const e = event(point, mods);
  const press = held.holdTabPress(w, tabId, e, null, row);
  clock += 40;
  held.clickHeldTabPress(w, tabId, e, press, onDoubleClick);
  return press;
}

const open = (w) => S().windows[w].tabIds;
const runs = () => devTabPresses().row_close_runs;

test("rapid clicks on a still pointer close each row that slides under it, never switching to one", () => {
  const { w, shown, ids } = rows();
  const from = runs();
  const renames = [];
  closeButton(ids[0]);
  rowClick(w, ids[1], { onDoubleClick: () => renames.push(ids[1]) });
  rowClick(w, ids[2], { onDoubleClick: () => renames.push(ids[2]) });
  closeButton(ids[3]);
  assert.deepEqual(open(w), [shown, ids[4]]);
  assert.equal(model.activeTabId(S(), w), shown, "no click switched tabs or loaded one");
  assert.deepEqual(renames, [], "no pair became a rename");
  assert.equal(runs() - from, 2);
});

test("a click on the closed row's spot after the double-click window, or away from it, is a plain click", () => {
  const { w, ids } = rows();
  closeButton(ids[0]);
  rowClick(w, ids[1], { gapMs: 600 });
  assert.ok(open(w).includes(ids[1]));
  assert.equal(model.activeTabId(S(), w), ids[1]);
  closeButton(ids[2]);
  rowClick(w, ids[3], { point: { x: CLOSE.x - 60, y: CLOSE.y } });
  assert.ok(open(w).includes(ids[3]));
  assert.equal(model.activeTabId(S(), w), ids[3]);
});

test("a modified click, a click with no pointer, or a tile or strip tab's press is never taken for another close", () => {
  const { w, ids } = rows();
  closeButton(ids[0]);
  rowClick(w, ids[1], { gapMs: 50, mods: { metaKey: true } });
  rowClick(w, ids[2], { gapMs: 50, point: null });
  rowClick(w, ids[3], { gapMs: 50, row: false });
  assert.deepEqual(ids.slice(1, 4).filter((id) => open(w).includes(id)), ids.slice(1, 4));
});

test("a click in another window at the same spot is a plain click there", () => {
  const { w, ids } = rows();
  const other = S().createWindow({ url: "https://other.com/" });
  const there = S().newTab(other, { url: "https://there.com/", background: true });
  closeButton(ids[0]);
  rowClick(other, there);
  assert.ok(S().windows[other].tabIds.includes(there));
  assert.equal(model.activeTabId(S(), other), there);
});

test("after − only unloads a pinned tab, its row stays put, so the next click there is a plain click", () => {
  const { w, ids } = rows();
  S().pinTabs([ids[2]], true);
  closeButton(ids[2]);
  assert.ok(open(w).includes(ids[2]), "− unloads and keeps the pinned tab");
  rowClick(w, ids[4]);
  assert.ok(open(w).includes(ids[2]) && open(w).includes(ids[4]), "nothing slid under the pointer, so nothing else closes");
  assert.equal(model.activeTabId(S(), w), ids[4]);
});

test("a split pane that takes a closed row's place closes alone; its partner stays open", () => {
  const { w, shown, ids } = rows();
  S().createSplit([ids[1], ids[2]]);
  closeButton(ids[0]);
  rowClick(w, ids[2]);
  assert.ok(!open(w).includes(ids[2]), "the pane under the pointer closed");
  assert.ok(open(w).includes(ids[1]), "the other pane stays open");
  assert.equal(model.activeTabId(S(), w), shown, "nothing was switched to");
});

test("a double-click on a row's title still pairs into a rename", () => {
  const { w, ids } = rows();
  const renames = [];
  const title = { x: 80, y: 40 };
  rowClick(w, ids[1], { gapMs: 2000, point: title, onDoubleClick: () => renames.push(ids[1]) });
  rowClick(w, ids[1], { point: title, onDoubleClick: () => renames.push(ids[1]) });
  assert.deepEqual(renames, [ids[1]]);
});

test("a ✕ close forgets a pending first click, so the next row's click can't pair with it", () => {
  const { w, ids } = rows();
  const renames = [];
  rowClick(w, ids[1], { gapMs: 2000, onDoubleClick: () => renames.push(ids[1]) });
  closeButton(ids[0], { gapMs: 60, point: { x: CLOSE.x, y: CLOSE.y + 200 } });
  rowClick(w, ids[1], { gapMs: 60, onDoubleClick: () => renames.push(ids[1]) });
  assert.deepEqual(renames, []);
});
