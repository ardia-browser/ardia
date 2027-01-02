import assert from "node:assert/strict";
import { getEventListeners } from "node:events";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const pageLook = readFileSync(new URL("../src/main/assets/ardia-browser/page-look.js", import.meta.url), "utf8");
const withClearance = dp => `${pageLook}(${dp})`;

test("fixed buttons at and between the original bottom probes reserve toolbar space", () => {
  const body = { innerText: "Checkout", dataset: {}, boxShadow: "none" };
  const cases = [[400, 128], [400, 228], [390, 173], [768, 300], [1440, 117], [390, 281, 1], [440, 0]];
  for (const [width, left, buttonWidth = 44] of cases) {
    const right = left + buttonWidth;
    const button = {
      parentElement: body, position: "fixed", matches: selector => selector.includes("button"),
      getBoundingClientRect: () => ({ top: 740, bottom: 784, height: 44, width: buttonWidth, left, right }),
    };
    const document = {
      body, documentElement: { scrollHeight: 1800 }, querySelectorAll: () => [],
      getElementById: () => null,
      elementsFromPoint: (x, y) => x >= left && x < right && y >= 740 && y < 784 ? [button, body] : [body],
    };
    const window = { innerWidth: width, innerHeight: 800 };
    const result = JSON.parse(vm.runInNewContext(withClearance(0), { window, document, getComputedStyle: node => node }));
    assert.equal(result.bottomBar, true, `width=${width}, left=${left}`);
  }
});

test("page look coalesces live color changes and retires the previous watcher", () => {
  const timers = new Map();
  const messages = [];
  const observers = new Set();
  const scheme = Object.assign(new EventTarget(), { matches: false });
  const wide = Object.assign(new EventTarget(), { matches: false });
  const body = { innerText: "Page", backgroundColor: "white" };
  const root = { scrollHeight: 800, appendChild() {} };
  const metas = [];
  const variables = { "var(--theme)": "teal", "light-dark(ivory, navy)": "ivory", currentColor: "maroon" };
  const bodyStyle = { localName: "style" };
  const document = Object.assign(new EventTarget(), {
    body, documentElement: root, head: {}, getElementById: () => null,
    querySelectorAll: selector => selector.startsWith("meta") ? metas : [],
    styleSheets: [{ ownerNode: bodyStyle }, { ownerNode: null }],
    createElement: () => ({ style: {}, remove() {} }),
  });
  class MutationObserver {
    constructor(callback) {
      this.callback = callback;
      this.targets = new Map();
      this.records = [];
      observers.add(this);
    }
    observe(target, options) { this.targets.set(target, options); }
    takeRecords() { return this.records.splice(0); }
    disconnect() { observers.delete(this); }
  }
  const window = Object.assign(new EventTarget(), {
    MutationObserver, innerWidth: 400, innerHeight: 800,
    ardiaPage: { postMessage: message => messages.push(message) },
    setTimeout(callback) { const id = Symbol(); timers.set(id, callback); return id; },
    clearTimeout(id) { timers.delete(id); },
  });
  const inject = () => JSON.parse(vm.runInNewContext(withClearance(0), {
    window, document, MutationObserver,
    matchMedia: query => query.includes("min-width") ? wide : scheme,
    getComputedStyle: node => node.style ? { color: variables[node.style.color] ?? node.style.color } : node,
  }));
  const readTheme = () => JSON.parse(window.__ardiaReadThemeColors());
  const mutate = (target, attributeName, type = "attributes") => {
    for (const observer of observers) {
      const options = observer.targets.get(target);
      if (!options) continue;
      const watches = options.attributeFilter ? options.attributeFilter.includes(attributeName) : options.attributes;
      if (type === "attributes" ? watches : options[type]) observer.callback([{ type, target, attributeName }]);
    }
  };
  const flush = (...expected) => {
    const callbacks = [...timers.values()];
    timers.clear();
    for (const callback of callbacks) callback();
    assert.deepEqual(messages.splice(0), expected);
    assert.equal(timers.size, 0);
  };
  const steps = [
    ["black", "background", () => { body.backgroundColor = "black"; for (let i = 0; i < 100; i++) mutate(root, "data-theme"); }],
    ["blue", "theme", () => { metas.push({ getAttribute: key => attrs[key] }); mutate(document.head, null, "childList"); }],
    ["red", "theme", () => { attrs.content = "red"; mutate(document.head, "content"); }],
    [null, "theme", () => { attrs.media = "(prefers-color-scheme: dark)"; mutate(document.head, "media"); }],
    ["red", "theme", () => { scheme.matches = true; scheme.dispatchEvent(new Event("change")); }],
    [null, "theme", () => { attrs.media = "(min-width: 600px)"; mutate(document.head, "media"); }],
    ["red", "theme", () => { wide.matches = true; window.dispatchEvent(new Event("resize")); }],
    ["teal", "theme", () => { attrs.content = "var(--theme)"; mutate(document.head, "content"); }],
    ["plum", "theme", () => { variables["var(--theme)"] = "plum"; mutate(root, "class"); }],
    ["olive", "theme", () => { variables["var(--theme)"] = "olive"; mutate(body, null, "childList"); }],
    ["ivory", "theme", () => { attrs.content = "light-dark(ivory, navy)"; mutate(document.head, "content"); }],
    ["navy", "theme", () => { variables["light-dark(ivory, navy)"] = "navy"; scheme.dispatchEvent(new Event("change")); }],
    ["maroon", "theme", () => { attrs.content = "currentColor"; mutate(document.head, "content"); }],
    ["salmon", "theme", () => { variables.currentColor = "salmon"; mutate(root, "class"); }],
    ["orchid", "theme", () => { variables.currentColor = "orchid"; mutate(bodyStyle, null, "characterData"); }],
    ["tomato", "theme", () => { variables.currentColor = "tomato"; mutate(bodyStyle, "media"); }],
    ["khaki", "theme", () => { variables.currentColor = "khaki"; for (const fn of getEventListeners(document, "load")) fn({ target: bodyStyle }); }],
    ["coral", "theme", () => { attrs.content = "coral"; mutate(metas[0], "content"); }],
    [null, "theme", () => { metas.length = 0; mutate(document.head, null, "childList"); }],
    ["green", "background", () => { body.backgroundColor = "green"; mutate(document.head, null, "characterData"); }],
    ["white", "background", () => { body.backgroundColor = "white"; for (const fn of getEventListeners(document, "transitionend")) fn({ target: body }); }],
  ];
  const attrs = { content: "blue" };
  assert.equal(inject().background, "white");
  const initialObservers = [...observers];
  for (let i = 0; i < 100; i++) mutate(body, "class");
  flush();
  for (const [value, key, act] of steps) {
    act();
    flush("themeChanged");
    assert.equal(readTheme()[key], value);
    assert.deepEqual([...observers], initialObservers);
  }
  mutate(body, "class");
  flush();
  document.head = {};
  mutate(root, null, "childList");
  flush("bottomControlsChanged");
  window.__ardiaStopBottomWatch();
  scheme.dispatchEvent(new Event("change"));
  assert.equal(window.__ardiaReadThemeColors, undefined);
  assert.equal(observers.size, 0);
  assert.equal(timers.size, 0);
});
