import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const RUNTIME_PATH = new URL("../assets/boosts/runtime.js", import.meta.url);
const RUNTIME_SRC = readFileSync(RUNTIME_PATH, "utf8");

function makeMockDom() {
  const listeners = new Map();
  const elements = [];
  class El {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.localName = tag.toLowerCase();
      this.nodeType = 1;
      this.id = "";
      this.dataset = {};
      this.attrs = new Map();
      this.classList = [];
      this.children = [];
      this.parentElement = null;
      this.isConnected = true;
      this.offsetParent = {};
      this.textContent = "";
      this.innerHTML = "";
      this._rect = { left: 20, top: 60, width: 240, height: 80, bottom: 140, right: 260 };
      this.style = {
        cssText: "",
        props: {},
        setProperty(k, v) { this.props[k] = v; },
        getPropertyValue(k) { return this.props[k] || ""; },
        getPropertyPriority() { return ""; },
        removeProperty(k) { delete this.props[k]; },
      };
      elements.push(this);
    }
    setAttribute(k, v) { this.attrs.set(k, String(v)); }
    getAttribute(k) { return this.attrs.get(k) ?? null; }
    removeAttribute(k) { this.attrs.delete(k); }
    replaceChildren() { this.children = []; }
    appendChild(child) {
      child.parentElement = this;
      this.children.push(child);
      return child;
    }
    remove() {
      this.isConnected = false;
      if (this.parentElement) {
        this.parentElement.children = this.parentElement.children.filter((c) => c !== this);
      }
      const idx = elements.indexOf(this);
      if (idx >= 0) elements.splice(idx, 1);
    }
    getBoundingClientRect() { return this._rect; }
    attachShadow() {
      const shadow = new El("shadow");
      this._shadow = shadow;
      return shadow;
    }
  }

  const html = new El("html");
  const head = new El("head");
  const body = new El("body");
  html.appendChild(head);
  html.appendChild(body);

  const section = new El("section");
  section.dataset.zapId = "trending-box";
  section.dataset.zapLabel = "Most Read card";
  section._rect = { left: 700, top: 200, width: 240, height: 320, bottom: 520, right: 940 };
  body.appendChild(section);

  const items = [1, 2, 3].map((i) => {
    const item = new El("div");
    item.classList = ["trending-item"];
    item.dataset.zapId = `trending-${i}`;
    item.dataset.zapLabel = "Trending item";
    item.dataset.zapGroup = "trending-item";
    item.dataset.zapSection = "trending-box";
    item._rect = { left: 710, top: 220 + i * 70, width: 220, height: 60, bottom: 280 + i * 70, right: 930 };
    section.appendChild(item);
    return item;
  });

  const promo = new El("div");
  promo.classList = ["promo-banner"];
  promo.dataset.zapId = "promo-banner";
  promo.dataset.zapLabel = "Promo banner";
  promo._rect = { left: 40, top: 70, width: 880, height: 48, bottom: 118, right: 920 };
  body.appendChild(promo);

  const matchesSelector = (el, sel) => {
    if (sel.startsWith("#")) return el.id === sel.slice(1);
    if (sel.startsWith('[data-zap-id="')) {
      const val = sel.slice(14, -2);
      return el.dataset.zapId === val;
    }
    if (sel.startsWith('[data-zap-group="')) {
      const val = sel.slice(17, -2);
      return el.dataset.zapGroup === val;
    }
    if (sel === '[data-ardia-boost-ghost="1"]') return el.getAttribute("data-ardia-boost-ghost") === "1";
    if (sel === "ardia-boost-grain") return el.localName === "ardia-boost-grain";
    if (sel.startsWith(".")) return el.classList.includes(sel.slice(1));
    return el.localName === sel;
  };

  let hitEl = items[0];
  const document = {
    documentElement: html,
    head,
    body,
    createElement: (tag) => new El(tag),
    getElementById: (id) => elements.find((e) => e.id === id) || null,
    querySelector: (sel) => elements.find((e) => matchesSelector(e, sel)) || null,
    querySelectorAll: (sel) => elements.filter((e) => matchesSelector(e, sel)),
    elementFromPoint: () => hitEl,
  };

  const fixed = { root: 10, body: null };
  const sizeOf = (el) => {
    const css = elements.find((e) => e.id === "__ardia_boost_size")?.textContent ?? "";
    const own = (part) => Number(new RegExp(`${part}\\{font-size:([\\d.]+)px`).exec(css)?.[1]) || null;
    const root = own('"1"\\]') ?? fixed.root;
    return `${el === html ? root : own(" body") ?? fixed.body ?? root}px`;
  };

  const sandbox = {
    window: null,
    document,
    innerWidth: 1280,
    innerHeight: 800,
    requestAnimationFrame: (fn) => fn(),
    getComputedStyle: (el) => ({ fontSize: sizeOf(el) }),
    CSS: { escape: (s) => s },
    Symbol,
    Object,
    Set,
    Array,
    Number,
    String,
    Math,
    Promise,
    Function,
    addEventListener(name, fn) {
      const list = listeners.get(name) || [];
      list.push(fn);
      listeners.set(name, list);
    },
    removeEventListener(name, fn) {
      const list = listeners.get(name) || [];
      listeners.set(name, list.filter((f) => f !== fn));
    },
  };
  sandbox.window = sandbox;
  const src = RUNTIME_SRC.replace("__ARDIA_BOOST_SECRET__", "424242");
  vm.runInNewContext(src, sandbox);
  return {
    fixed,
    sizeOf: (name) => sizeOf(name === "root" ? html : body),
    api: sandbox[Symbol.for("ardia.boosts")],
    document,
    listeners,
    section,
    items,
    promo,
    setHit: (el) => { hitEl = el; },
  };
}

test("Boost runtime proves challenge, applies theme/type/zaps/css, runs JS, and clears cleanly", () => {
  const { api, document } = makeMockDom();
  assert.equal(api.prove(77), (((424242 ^ 77) >>> 0) * 65537 + 77));

  const res = api.apply({
    enabled: true,
    uiDark: false,
    theme: { stops: [[0.24, 0.71, 0.54]], intensity: 0.4, grain: 0.2, mode: "light" },
    font: "serif",
    sizePct: 115,
    textCase: "uppercase",
    zappedSelectors: [".promo-banner"],
    codeEnabled: true,
    css: ".article-title { letter-spacing: -0.03em; }",
  });
  assert.equal(res.applied, true);
  assert.equal(document.documentElement.dataset.ardiaBoost, "1");
  const styleText = document.getElementById("__ardia_boost_style").textContent;
  assert.match(styleText, /--ardia-boost-bg:/);
  assert.match(styleText, /font-family:"Newsreader"/);
  assert.match(document.getElementById("__ardia_boost_size").textContent, /font-size:11\.50px!important/);
  assert.match(styleText, /text-transform:uppercase!important/);
  assert.match(styleText, /\.promo-banner:not\(\[data-ardia-boost-ghost="1"\]\)\{display:none!important\}/);
  assert.equal(document.getElementById("__ardia_boost_user_css").textContent, ".article-title { letter-spacing: -0.03em; }");
  assert.ok(document.querySelector("ardia-boost-grain"));

  const jsOk = api.runJs("return 21 * 2");
  assert.equal(jsOk.ok, true);
  assert.equal(jsOk.output, "42");
  const err = api.runJs("throw new Error('boom')");
  assert.equal(err.ok, false);
  assert.match(err.error, /boom/);

  assert.equal(api.apply({ enabled: false }).applied, false);
  assert.equal(document.getElementById("__ardia_boost_style"), null);
  assert.equal(document.querySelector("ardia-boost-grain"), null);
});

test("Bright CRA Zap resolves 1-4 intensity scopes, never adds a dark scrim, and previews ghosts", async () => {
  const { api, document, listeners, items, section, promo } = makeMockDom();
  assert.equal(api.resolveTargetsForTest(items[0], 1).length, 1);
  assert.equal(api.resolveTargetsForTest(items[0], 3).length, 3);
  assert.equal(api.resolveTargetsForTest(items[0], 4)[0], section);

  api.ghostPreview([".promo-banner"]);
  assert.equal(promo.getAttribute("data-ardia-boost-ghost"), "1");
  assert.ok(document.querySelector("ardia-boost-ghost-callout"));
  api.clearGhostPreview();
  assert.equal(promo.getAttribute("data-ardia-boost-ghost"), null);
  assert.equal(document.querySelector("ardia-boost-ghost-callout"), null);

  const pending = api.startZap(3);
  const zapHost = document.querySelector("ardia-boost-zap");
  assert.ok(zapHost);
  assert.ok(!zapHost._shadow.children[0].textContent.includes("rgba(0,0,0"));
  const move = listeners.get("pointermove")[0];
  move({ clientX: 750, clientY: 300 });
  const click = listeners.get("click")[0];
  click({ isTrusted: true, button: 0, clientX: 750, clientY: 300, preventDefault() {}, stopImmediatePropagation() {} });
  const result = await pending;
  assert.equal(result.kind, "zapped");
  assert.equal(result.selectors.length, 3);
  assert.match(result.label, /Similar trending items/i);
  for (const item of items) assert.equal(item.style.getPropertyValue("display"), "none");

  api.apply({ enabled: true, font: "system", sizePct: 100, textCase: "none", zappedSelectors: result.selectors });
  for (const item of items) assert.equal(item.style.getPropertyValue("display"), "");
  assert.match(document.getElementById("__ardia_boost_style").textContent, /display:none!important/);

  api.apply({ enabled: false });
  assert.equal(document.getElementById("__ardia_boost_style"), null);
  for (const item of items) assert.equal(item.style.getPropertyValue("display"), "");
});

const key = (press) => ({ isTrusted: true, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, blocked: false, preventDefault() { this.blocked = true; }, stopImmediatePropagation() {}, ...press });

test("Zap leaves shortcuts, redo and text editing to the page", async () => {
  const { api, listeners, document } = makeMockDom();
  api.apply({ enabled: true, zappedSelectors: [".promo-banner"] });
  const pending = api.startZap(2, "meta");
  const down = listeners.get("keydown")[0];
  const field = document.createElement("textarea");
  for (const press of [
    { key: "[", metaKey: true }, { key: "]", ctrlKey: true }, { key: "]", target: field },
    { key: "z", metaKey: true, shiftKey: true }, { key: "z", ctrlKey: true }, { key: "z", metaKey: true, target: field },
  ]) {
    const event = key(press);
    down(event);
    assert.equal(event.blocked, false, JSON.stringify({ ...press, target: undefined }));
  }
  const undo = key({ key: "z", metaKey: true });
  down(undo);
  assert.equal(undo.blocked, true);
  assert.equal((await pending).kind, "undo");

  api.apply({ enabled: false });
  const next = api.startZap(2, "meta");
  const idle = key({ key: "z", metaKey: true });
  listeners.get("keydown").at(-1)(idle);
  assert.equal(idle.blocked, false, "nothing is left to undo");
  const bare = key({ key: "]" });
  listeners.get("keydown").at(-1)(bare);
  assert.deepEqual({ ...(await next) }, { kind: "intensity", level: 3 });
});

test("a click on empty page space hides nothing, not even the element hovered before", () => {
  const { api, document, listeners, items, setHit } = makeMockDom();
  api.startZap(1, "meta");
  const at = { clientX: 750, clientY: 300 };
  listeners.get("pointermove")[0](at);
  setHit(document.body);
  listeners.get("click")[0]({ ...at, isTrusted: true, button: 0, preventDefault() {}, stopImmediatePropagation() {} });
  assert.equal(items[0].style.getPropertyValue("display"), "");
});

test("an element whose selector could not be stored stays visible", () => {
  const { api, listeners, items, document } = makeMockDom();
  items[0].dataset.zapId = `x${"é".repeat(300)}`;
  items[0].parentElement = null;
  api.startZap(1, "meta");
  const at = { clientX: 750, clientY: 300 };
  listeners.get("pointermove")[0](at);
  listeners.get("click")[0]({ ...at, isTrusted: true, button: 0, preventDefault() {}, stopImmediatePropagation() {} });
  assert.equal(items[0].style.getPropertyValue("display"), "");
  assert.ok(document.querySelector("ardia-boost-zap"), "Zap goes on");
});

test("text size scales what the site set, in rem or in fixed pixels, and returns to it", () => {
  const { api, fixed, sizeOf } = makeMockDom();
  api.apply({ enabled: true, sizePct: 90 });
  assert.equal(sizeOf("root"), "9px", "a 10px root gets smaller, not larger");
  api.apply({ enabled: true, sizePct: 120 });
  assert.equal(sizeOf("root"), "12px", "sizes never add up");
  fixed.body = 15;
  api.apply({ enabled: true, sizePct: 120 });
  assert.equal(sizeOf("body"), "18px");
  api.apply({ enabled: true, sizePct: 100, css: "a{}", codeEnabled: true });
  assert.equal(sizeOf("root"), "10px");
});

test("every color of a theme reaches the page", () => {
  const { api, document } = makeMockDom();
  const css = (stops) => {
    api.apply({ enabled: true, theme: { stops, intensity: 0.5, grain: 0, mode: "light" } });
    return document.getElementById("__ardia_boost_style").textContent;
  };
  const [red, green, blue] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  assert.doesNotMatch(css([red]), /linear-gradient/);
  assert.notEqual(css([red, green]), css([red, blue]));
  assert.notEqual(css([red, green, blue]), css([red, green, red]));
});

test("a scope step from the page keeps the highlight", async () => {
  const { api, document, listeners } = makeMockDom();
  const pending = api.startZap(1, "meta");
  listeners.get("pointermove")[0]({ clientX: 750, clientY: 300 });
  listeners.get("keydown")[0](key({ key: "]" }));
  const { level } = await pending;
  api.startZap(level, "meta");
  const [, , outline] = document.querySelector("ardia-boost-zap")._shadow.children;
  assert.equal(outline.style.display, "block");
});
