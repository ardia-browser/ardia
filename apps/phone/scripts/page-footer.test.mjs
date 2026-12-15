import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { getEventListeners } from "node:events";
import test from "node:test";
import vm from "node:vm";

const script = readFileSync(new URL("../../../packages/phone/android/src/main/assets/ardia-browser/page-look.js", import.meta.url), "utf8");

test("end clearance follows the full-width footer without accumulating padding or listeners", () => {
  const root = { clientWidth: 400, scrollHeight: 1800, scrollTop: 0 };
  const body = {
    innerText: "Results",
    dataset: {},
    paddingBottom: "4px",
    backgroundColor: "rgb(34, 36, 43)",
    boxShadow: "none",
    getBoundingClientRect: () => ({ bottom: root.scrollHeight - root.scrollTop }),
  };
  const footer = { backgroundColor: "rgb(20, 22, 25)", getBoundingClientRect: () => ({ width: 400 }) };
  const listeners = new EventTarget();
  let style;
  const document = {
    body, documentElement: root, scrollingElement: root,
    head: { appendChild: node => { style = node; } },
    querySelectorAll: () => [],
    getElementById: () => style,
    createElement: () => ({ isConnected: true, remove: () => { style = null; } }),
    elementsFromPoint: (_, y) => y === 698 ? [footer, body] : [body],
  };
  const window = {
    innerWidth: 400, innerHeight: 800,
    addEventListener: listeners.addEventListener.bind(listeners),
    removeEventListener: listeners.removeEventListener.bind(listeners),
  };
  const inspect = () => vm.runInNewContext(script, { window, document, getComputedStyle: node => node });
  inspect();
  inspect();
  assert.equal(getEventListeners(listeners, "scroll").length, 1);
  assert.match(style.textContent, /padding-bottom:100px/);
  assert.doesNotMatch(style.textContent, /box-shadow/);
  root.scrollTop = 1000;
  listeners.dispatchEvent(new Event("scroll"));
  assert.match(style.textContent, /inset 0 -96px 0 rgb\(20, 22, 25\)/);
  root.scrollHeight = 800;
  inspect();
  assert.equal(getEventListeners(listeners, "scroll").length, 0);
  assert.equal(getEventListeners(listeners, "resize").length, 0);
  assert.equal(style, null);
});

test("dismissing and reopening a popup rechecks docking without a navigation", () => {
  const root = { scrollHeight: 1800, scrollTop: 0, getRootNode: () => ({}) };
  const body = { parentElement: root, innerText: "Delivery", dataset: {}, paddingBottom: "0px", boxShadow: "none" };
  const control = color => ({
    parentElement: body, backgroundColor: color, position: "fixed", closest: () => null,
    matches: () => true, getBoundingClientRect: () => ({ top: 700, bottom: 800, height: 100, width: 400, left: 0, right: 400 }),
  });
  const sheet = control("rgb(25, 25, 25)");
  const nav = control("rgb(40, 40, 40)");
  let controls = [sheet];
  let style;
  const document = Object.assign(new EventTarget(), {
    body, documentElement: root, scrollingElement: root,
    head: { appendChild: node => { style = node; } },
    querySelectorAll: () => [],
    getElementById: () => style,
    createElement: () => ({ isConnected: true, remove: () => { style = null; } }),
    elementsFromPoint: () => [...controls, body],
  });
  const messages = [];
  let changed;
  let check;
  class MutationObserver {
    constructor(callback) { changed = callback; }
    observe() {}
    disconnect() {}
  }
  const window = Object.assign(new EventTarget(), {
    innerWidth: 400, innerHeight: 800, MutationObserver,
    ardiaPage: { postMessage: message => messages.push(message) },
    setTimeout: callback => { check = callback; return 1; },
    clearTimeout: () => { check = null; },
  });
  const inspect = () => JSON.parse(vm.runInNewContext(script, { window, document, MutationObserver, getComputedStyle: node => node }));
  assert.equal(inspect().bottomBar, true);
  controls = [];
  changed();
  check();
  assert.equal(messages.pop(), "bottomControlsChanged");
  assert.equal(inspect().bottomBar, false);
  assert.ok(style);
  controls = [sheet, nav];
  document.dispatchEvent(new Event("click"));
  check();
  assert.equal(messages.pop(), "bottomControlsChanged");
  assert.equal(inspect().bottomBarColor, sheet.backgroundColor);
  assert.equal(style, null);
  controls = [nav];
  changed();
  check();
  assert.equal(messages.pop(), "bottomControlsChanged");
  assert.equal(inspect().bottomBarColor, nav.backgroundColor);
  changed();
  check();
  assert.deepEqual(messages, []);
  assert.equal(getEventListeners(document, "click").length, 1);
});

test("a slotted menu item leads to its fixed dialog even when the sheet fills most of the screen", () => {
  const body = { innerText: "Options", dataset: {}, boxShadow: "none" };
  const element = (top, height, parentElement) => ({
    parentElement, position: "static", closest: () => null, matches: () => false,
    getBoundingClientRect: () => ({ top, bottom: top + height, height, width: 400, left: 0, right: 400 }),
  });
  const host = element(0, 0, body);
  const panel = {
    ...element(160, 640, host), position: "fixed", backgroundColor: "rgb(255, 255, 255)",
    matches: selector => selector.includes('[role="dialog"]'),
  };
  const slot = element(0, 0, panel);
  const item = { ...element(750, 50, host), assignedSlot: slot };
  const document = {
    body, documentElement: { scrollHeight: 2200 }, querySelectorAll: () => [],
    getElementById: () => null, elementsFromPoint: () => [item, host, body],
  };
  const window = { innerWidth: 400, innerHeight: 800 };
  const result = JSON.parse(vm.runInNewContext(script, { window, document, getComputedStyle: node => node }));
  assert.equal(result.bottomBar, true);
  assert.equal(result.bottomBarColor, panel.backgroundColor);
});

test("shadow-DOM bottom sheet and flex-end modal backdrop sheets are both detected with their panel color", () => {
  const body = { innerText: "Feed", dataset: {}, boxShadow: "none" };
  const element = (top, height, parentElement) => ({
    parentElement, position: "static", closest: () => null, matches: () => false, querySelector: () => null,
    getBoundingClientRect: () => ({ top, bottom: top + height, height, width: 400, left: 0, right: 400 }),
  });
  const shadowSheet = {
    ...element(220, 580, null), position: "fixed", backgroundColor: "rgb(20, 20, 22)",
  };
  const shadowHost = {
    ...element(0, 0, body),
    shadowRoot: { elementsFromPoint: () => [shadowSheet] },
  };
  const shadowDoc = {
    body, documentElement: { scrollHeight: 2400 }, querySelectorAll: () => [],
    getElementById: () => null, elementsFromPoint: () => [shadowHost, body],
  };
  const window = { innerWidth: 400, innerHeight: 800 };
  const shadowResult = JSON.parse(vm.runInNewContext(script, { window, document: shadowDoc, getComputedStyle: node => node }));
  assert.equal(shadowResult.bottomBar, true);
  assert.equal(shadowResult.bottomBarColor, shadowSheet.backgroundColor);

  const backdrop = {
    ...element(0, 800, body), position: "fixed", backgroundColor: "rgba(0, 0, 0, 0.5)",
  };
  const flexSheet = {
    ...element(300, 500, backdrop), position: "relative", backgroundColor: "rgb(245, 245, 245)",
  };
  const flexItem = { ...element(740, 48, flexSheet), matches: s => s.includes("button") };
  const flexDoc = {
    body, documentElement: { scrollHeight: 2400 }, querySelectorAll: () => [],
    getElementById: () => null, elementsFromPoint: () => [flexItem, flexSheet, backdrop, body],
  };
  const flexResult = JSON.parse(vm.runInNewContext(script, { window, document: flexDoc, getComputedStyle: node => node }));
  assert.equal(flexResult.bottomBar, true);
  assert.equal(flexResult.bottomBarColor, flexSheet.backgroundColor);
});
