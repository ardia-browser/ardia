import assert from "node:assert/strict";
import { startBrowser } from "../lib/flows.mjs";
import { sessionSeed } from "../lib/seed.mjs";
import { js, pause, until } from "../lib/util.mjs";

const CLICKS = 4;
const HOLD_MS = 25;
const SETTLE_MS = 1200;
const REDRAWN_MS = 100;
const LISTS = [
  { label: "top", name: "the top of a short list", tabs: 14, row: 0 },
  { label: "scrolled", name: "a long list scrolled to its end", tabs: 60, row: -8 },
];

const rowNamed = (name) => `(() => {
  let best = null;
  for (const node of document.querySelectorAll("div")) {
    if ((node.innerText ?? "").trim() !== ${js(name)}) continue;
    const r = node.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || r.left > 400 || r.top < 0 || r.bottom > innerHeight) continue;
    const [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
    const hit = document.elementFromPoint(x, y);
    if (hit && (node.contains(hit) || hit.contains(node)) && (!best || r.width * r.height < best.area)) best = { x, y, area: r.width * r.height };
  }
  return best;
})()`;
const CLOSE_BUTTON = '[role="button"][aria-label^="Close Tab"]';
const closeButtonPoint = `(() => {
  const r = [...document.querySelectorAll(${js(CLOSE_BUTTON)})].map((node) => node.getBoundingClientRect()).find((each) => each.width > 0);
  return r ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null;
})()`;
const renaming = `[...document.querySelectorAll("input")].some((field) => field.placeholder === "Tab name" || field.placeholder.startsWith("Acceptance page"))`;
const recordPresses = `(() => {
  window.f32 = { releases: 0 };
  const activeId = ({ windows }) => Object.values(windows).map((w) => w.activeTabIds[w.profileId]).join();
  ardiaLinux.store.subscribe((s, was) => { window.f32.switched ||= activeId(s) !== activeId(was); });
  new MutationObserver(() => { window.f32.renamed ||= ${renaming}; }).observe(document.body, { childList: true, subtree: true });
  window.addEventListener("mousedown", (e) => {
    let row = null;
    for (let node = e.target; node && !row; node = node.parentElement) row = (node.innerText ?? "").match(/Acceptance page \\d+/g);
    window.f32.presses.push({ row: row?.length === 1 ? row[0] : null, button: !!e.target.closest(${js(CLOSE_BUTTON)}) });
  }, { capture: true, passive: true });
  window.addEventListener("mouseup", () => { window.f32.releases++; }, { passive: true });
})()`;

export default {
  id: "F32",
  issue: 4902,
  title: "Rapid clicks on a sidebar row's close button close successive tabs, switch to none and never start a rename",
  deadline: 240000,
  async run(t) {
    for (const list of LISTS) await rapidCloses(t, list);
  },
};

async function rapidCloses(t, { label, name, tabs, row }) {
  const session = sessionSeed({ windows: [{ id: "main", urls: Array.from({ length: tabs }, (_, index) => t.fixtures.url.page(index + 1, "rapid-close")) }] });
  Object.values(session.tabs).forEach((tab, index) => (tab.title = `Acceptance page ${index + 1}`));
  const { app, shell } = await startBrowser(t, { name: label, session });
  const state = () => shell.state(`const w = s.windows[windowId]; return { active: s.tabs[w.activeTabIds[w.profileId]]?.title, titles: w.tabIds.map((id) => s.tabs[id].title) };`);
  const mouse = (type, x, y, extra = {}) => shell.session.send("Input.dispatchMouseEvent", { type, x, y, ...extra });
  const button = (type, x, y, clickCount) => mouse(type, x, y, { button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount });
  const point = (expression, what) => until(() => shell.eval(expression), { timeout: 15000, label: what });
  await shell.eval(recordPresses);

  const aim = async () => {
    if (label === "scrolled") await mouse("mouseWheel", 100, 400, { deltaX: 0, deltaY: 5000 });
    await mouse("mouseMoved", 900, 300);
    await pause(SETTLE_MS);
    const before = await state();
    const first = before.titles.at(row);
    const at = await point(rowNamed(first), `the row ${first}`);
    await mouse("mouseMoved", at.x, at.y);
    const { x, y } = await point(closeButtonPoint, "the hovered row's close button");
    await mouse("mouseMoved", x, y);
    await pause(SETTLE_MS);
    await shell.eval("Object.assign(window.f32, { presses: [], switched: false, renamed: false })");
    return { first, x, y, before };
  };
  const clicks = async (x, y, count, gapMs) => {
    const sent = [];
    const started = performance.now();
    for (let click = 0; click < count; click++) {
      await pause(Math.max(0, started + click * gapMs - performance.now()));
      sent.push(button("mousePressed", x, y, (click % 3) + 1));
      await pause(HOLD_MS);
      sent.push(button("mouseReleased", x, y, (click % 3) + 1));
    }
    await pause(Math.max(0, started + count * gapMs - performance.now()));
    return sent;
  };
  const outcome = async (evidence, sent, before) => {
    await Promise.all([...sent, pause(SETTLE_MS)]);
    const { presses, switched, renamed } = await shell.eval("window.f32");
    const after = await state();
    const result = { presses, closed: before.titles.filter((each) => !after.titles.includes(each)).sort(), active: [before.active, after.active], switched, renamed };
    await t.evidence(evidence, result);
    await t.screenshot(shell, evidence);
    assert.equal(result.renamed, false, "a rapid click after a close must not open the rename field");
    assert.deepEqual([switched, after.active], [false, before.active], "a rapid click after a close must not switch tabs");
    return { ...result, rows: presses.map((each) => each.row) };
  };

  for (const gapMs of [60, 150]) await t.check(`at ${name}, ${CLICKS} clicks ${gapMs} ms apart on a still pointer close the rows they press, switch to none and never rename`, async () => {
    const { first, x, y, before } = await aim();
    const { rows, closed, presses } = await outcome(`${label}-${gapMs}ms`, await clicks(x, y, CLICKS, gapMs), before);
    assert.equal(rows.length, CLICKS, "every click reaches the sidebar");
    assert.equal(rows[0], first, "the first click lands on the aimed row");
    assert.ok(closed.every((each) => rows.includes(each)), "each click closes the row it pressed and nothing else");
    assert.ok(closed.length === CLICKS || (gapMs < REDRAWN_MS && closed.length > 1), "every click closes another tab, unless the list redrew under it");
    assert.ok(await shell.eval(`!!document.elementFromPoint(${x}, ${y})?.closest(${js(CLOSE_BUTTON)})`), "the row left under the pointer shows its close button");
    return { closed, presses };
  });

  if (label === "scrolled") await t.check(`at ${name}, a press after a close that is dragged off closes nothing and switches nothing`, async () => {
    const { x, y, before } = await aim();
    const sent = [...await clicks(x, y, 2, REDRAWN_MS), button("mousePressed", x, y, 3)];
    for (let step = 1; step <= 8; step++) {
      await pause(20);
      sent.push(mouse("mouseMoved", x - step * 8, y, { button: "left", buttons: 1 }));
    }
    sent.push(button("mouseReleased", x - 64, y, 1));
    const { rows, closed, presses } = await outcome(`${label}-dragged-off`, sent, before);
    assert.deepEqual([rows.length, presses[2].button], [3, false], "the dragged press is on a row's body");
    assert.deepEqual(closed, rows.slice(0, 2).sort(), "only the two clicks close a tab");
    return { presses };
  });

  if (label === "scrolled") await t.check("a double-click on a row's title still starts a rename", async () => {
    const target = (await state()).titles.at(row);
    const { x, y } = await point(rowNamed(target), "a remaining tab row");
    await shell.eval("window.f32.releases = 0");
    for (const clickCount of [1, 2]) await shell.mouse(x, y, { clickCount });
    await point(renaming, "the rename field");
    assert.equal(await shell.eval("window.f32.releases"), 2, "both mouse releases must reach the window");
    return { renamed: target };
  });
  await t.stop(app);
}
