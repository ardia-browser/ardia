import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, test } from "node:test";
const { useBrowser } = await import("../browser/store.ts");
const { activeTabId } = await import("../browser/model.ts");
const held = await import("./heldTabPress.ts");
const run = await import("./rowCloseRun.ts");
const desktopRow = await import("./rowDoubleClick.desktop.ts");
const { devTabPresses } = await import("../telemetry/tabPresses.ts");
const client = await import("../telemetry/client.ts");

const S = () => useBrowser.getState();
let clock = 1_000_000;
performance.now = () => clock;
client.setSharing(true, "settings");
after(() => client.setSharing(false, "settings"));

const CLOSE = { x: 220, y: 40 };
const [BODY, ELSEWHERE, CONTROL] = [null, null, {}].map((control) => ({ closest: () => control }));
const buttons = new EventTarget();
const { rowRunMouse } = desktopRow.createRowClicks(buttons);
rowRunMouse.onPress = run.endRunOnStray;
const raise = (type, { button = 0, point = CLOSE, ...modifiers } = {}) => buttons.dispatchEvent(Object.assign(new Event(type), { button, pageX: point?.x, pageY: point?.y, ...modifiers }));
const event = (type, { point = CLOSE, target = BODY, ...native } = {}) => ({ currentTarget: { contains: (node) => node !== ELSEWHERE }, target, nativeEvent: { type, target, pageX: point?.x, pageY: point?.y, detail: 1, ...native } });
const settled = () => new Promise((done) => setTimeout(done, 0));
const open = (w) => S().windows[w].tabIds;
const another = (w) => S().newTab(w, { url: "https://another.com/", background: true });
const renames = [];

function rows(count = 5) {
  S().hydrate({});
  const w = S().createWindow({ url: "https://shown.com/" });
  const [shown] = open(w);
  clock += 5000;
  return { w, shown, ids: Array.from({ length: count }, () => another(w)) };
}

function closeButton(w, tabId = another(w), point = CLOSE) {
  clock += 100;
  run.pressRowClose(w, tabId, event("click", { point }));
}

function press(w, tabId, { gapMs = 100, type = "mousedown", ...native } = {}) {
  clock += gapMs;
  raise("mousedown", { point: native.point });
  const slot = run.rowCloseRun(w, tabId, rowRunMouse);
  return { slot, joined: slot.onStartShouldSetResponderCapture(event(type, native)) };
}

const click = (w, tabId, e = event("click")) => run.takeRunClick(w, tabId, e, rowRunMouse) || held.clickHeldTabPress(w, tabId, e, null, { rename: () => renames.push(tabId) });

async function joinedClick(w, tabId, { mouse, ...up } = {}) {
  const { slot, joined } = press(w, tabId);
  assert.equal(joined, true);
  await settled();
  assert.ok(open(w).includes(tabId), "the press closes nothing");
  raise("mouseup", mouse);
  slot.onResponderRelease(event("mouseup", up));
  click(w, tabId);
  assert.ok(open(w).includes(tabId), "the row outlives its click, so the click never falls to another row");
  await settled();
}

const unchanged = (w, shown, ids) => assert.deepEqual([open(w), activeTabId(S(), w), renames], [[shown, ...ids], shown, []]);

test("clicks on a still pointer after a close button's close each row on release, switching and renaming none", async () => {
  const { w, shown, ids } = rows();
  const from = devTabPresses();
  closeButton(w, ids[0]);
  await joinedClick(w, ids[1]);
  await joinedClick(w, ids[2], { target: CONTROL });
  unchanged(w, shown, ids.slice(3));
  const now = devTabPresses();
  assert.deepEqual([now.row_close_runs - from.row_close_runs, now.presses - from.presses], [2, 0]);
});

test("a press in a run that is dragged, or let go outside the slop, with a modifier or by another button, closes and switches nothing and ends the run", async () => {
  const { w, shown, ids } = rows();
  for (const up of [{ point: { x: CLOSE.x, y: CLOSE.y + 12 } }, { mouse: { button: 1 } }, ...["ctrlKey", "altKey", "shiftKey", "metaKey"].map((key) => ({ mouse: { [key]: true } }))]) {
    closeButton(w);
    await joinedClick(w, ids[1], up);
    assert.equal(press(w, ids[1]).joined, false);
  }
  closeButton(w);
  const { slot } = press(w, ids[1]);
  assert.equal(slot.onResponderTerminationRequest(event("mousemove")), true, "a drag takes the press over");
  assert.equal(slot.onResponderTerminationRequest(event("scroll")), false, "the scroll a close causes doesn't");
  slot.onResponderTerminate(event("mousemove"));
  click(w, ids[1]);
  await settled();
  assert.equal(press(w, ids[1]).joined, false);
  closeButton(w);
  await joinedClick(w, ids[1], { target: ELSEWHERE });
  assert.equal(press(w, ids[1]).joined, true, "a list that moves a row off a still pointer closes nothing but keeps the run");
  unchanged(w, shown, ids);
});

test("a press in a run that ends with no click never swallows a later one", () => {
  for (const later of [() => event("click", { detail: 0 }), () => event("keyup", { detail: undefined }), () => raise("mousedown") && event("click")]) {
    const { w, ids } = rows();
    closeButton(w, ids[0]);
    assert.equal(press(w, ids[1]).joined, true);
    click(w, ids[1], later());
    assert.equal(activeTabId(S(), w), ids[1]);
  }
});

test("only a plain mouse press on the row's body, within the double-click time and 10 pt of the last close, joins a run", () => {
  const { w, ids } = rows();
  for (const options of [{ gapMs: 500 }, { point: { x: CLOSE.x - 10, y: CLOSE.y } }, { point: null }, { target: CONTROL }, { target: null }, { type: "touchstart" }, { type: "keydown" }]) {
    closeButton(w);
    assert.equal(press(w, ids[1], options).joined, false, JSON.stringify(options));
  }
  for (const stray of [{ button: 1 }, { button: 2 }, { point: { x: CLOSE.x + 10, y: CLOSE.y } }, { ctrlKey: true }, { altKey: true }, { shiftKey: true }, { metaKey: true }]) {
    closeButton(w);
    raise("mousedown", stray);
    assert.equal(press(w, ids[1]).joined, false, JSON.stringify(stray));
  }
  closeButton(w);
  raise("mousedown");
  run.pressRowClose(w, "gone", event("click"));
  assert.equal(press(w, ids[1]).joined, true, "a click on a row already closed but still drawn keeps the run");
  closeButton(w, another(w), null);
  assert.equal(press(w, ids[1]).joined, false, "a keyboard close starts no run");
  closeButton(w);
  assert.equal(press(w, ids[1], { gapMs: 490, point: { x: CLOSE.x, y: CLOSE.y + 9 } }).joined, true);
});

test("a run never unloads a pinned row, removes its pin, closes the window's last tab or reaches another window", () => {
  const { w, shown, ids } = rows();
  const removed = another(w);
  S().pinTabs([ids[0], ids[1], removed], true, true);
  for (const id of [ids[0], shown]) S().activate(id);
  closeButton(w);
  closeButton(w, ids[0]);
  assert.equal(press(w, ids[2]).joined, false, "− keeps its pinned row, so it arms nothing and ends the run");
  for (let click = 0; click < 3; click++) closeButton(w, removed);
  assert.equal(S().tabs[removed], undefined);
  assert.equal(press(w, ids[2]).joined, false, "✕ that removes a pin arms nothing, nor does a click on its row before it is redrawn");
  closeButton(w);
  assert.equal(press(w, ids[1]).joined, false);
  for (const id of [ids[0], ids[1]]) assert.ok(S().tabs[id].pin);
  const other = S().createWindow({ url: "https://other.com/" });
  closeButton(w);
  assert.equal(press(other, another(other)).joined, false);
  const last = rows(1);
  closeButton(last.w, last.ids[0]);
  assert.equal(press(last.w, last.shown).joined, false);
});

test("a split pane in a run closes alone, and a row gone before its close isn't counted", async () => {
  const { w, shown, ids } = rows();
  S().createSplit([ids[1], ids[2]]);
  closeButton(w, ids[0]);
  await joinedClick(w, ids[2]);
  unchanged(w, shown, [ids[1], ids[3], ids[4]]);
  const { row_close_runs } = devTabPresses();
  const { slot } = press(w, ids[3]);
  raise("mouseup");
  slot.onResponderRelease(event("mouseup"));
  S().closeTabs([ids[3]]);
  await settled();
  assert.equal(devTabPresses().row_close_runs, row_close_runs);
});

test("only the desktop host's sidebar rows and split panes take part in a run, and a row's own buttons never press it", () => {
  assert.equal(run.rowCloseRun("w", "t"), null, "the Mac app's rows get no run");
  const read = (file) => readFileSync(new URL(`../../components/${file}`, import.meta.url), "utf8");
  const row = { contains: (node) => node === CONTROL };
  const pressesButton = (button, currentTarget = row) => desktopRow.pressesButtonInside({ target: { closest: () => button }, currentTarget });
  assert.deepEqual([CONTROL, null, row, {}].map((button) => pressesButton(button)), [true, false, false, false], "a button that has just mounted in a row isn't the row's press");
  assert.match(read("sidebar/TabPressArea.tsx"), /onPressIn=\{\(e\) => \{\s*if \(pressesButtonInside\(e\)\) return;/);
  assert.match(read("sidebar/TabPressArea.tsx"), /onPress=\{\(e\) => takeRunClick\(windowId, tab\.id, e\) \|\| clickHeldTabPress\(/);
  assert.match(read("../state/sidebar/rowCloseRun.ts"), /^if \(rowRunMouse\) rowRunMouse\.onPress = endRunOnStray;$/m);
  assert.match(read("sidebar/TabRow.tsx"), /return run \? <View \{\.\.\.hoverProps\} \{\.\.\.\(renaming \? null : run\)\}>\{row\}<\/View> : row;/, "a run's presses land on the row's layout slot, not on the view its slide moves");
  assert.match(read("sidebar/TabRow.tsx"), /modifiersOf\(e\)\.altKey \? pullPaneOut\(tab\.id\) : pressRowClose\(windowId, tab\.id, e\)/);
  assert.match(read("sidebar/TabRow.tsx"), /<View \{\.\.\.hoverProps\} \{\.\.\.rowCloseRun\(windowId, tabId\)\} onLayout=/);
});
