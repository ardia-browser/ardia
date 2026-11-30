import assert from "node:assert/strict";
import { test } from "node:test";
import vm from "node:vm";
const { READABILITY, READERABLE, READABILITY_VERSION } = await import("./readabilitySource.ts");
const { readerCall, readerCheckCall, readerOpenCall, readerToggleCall } = await import("./readerPage.ts");
const { READER_COLUMN_WIDTHS, READER_SHEET, READER_SIZES, READER_SIZE_NAMES, READER_THEMES, READER_WIDTHS } = await import("./tokens.ts");
const { SETTING_SPECS } = await import("../settings/settings.ts");

test("the vendored extractor evaluates to Readability and isProbablyReaderable without leaving a global behind", () => {
  const context = vm.createContext({});
  const readability = vm.runInContext(READABILITY, context);
  const readerable = vm.runInContext(READERABLE, context);
  assert.equal(typeof readability, "function");
  assert.equal(typeof readability.prototype.parse, "function");
  assert.equal(typeof readerable, "function");
  assert.deepEqual(Object.keys(context), []);
  assert.match(READABILITY_VERSION, /^\d+\.\d+\.\d+$/);
});

test("every page call is one script body that posts its result", () => {
  const look = { theme: "sepia", size: 2, font: "sans", width: "wide" };
  for (const code of [readerCheckCall(), readerToggleCall(look), readerOpenCall(look), readerCall("state"), readerCall("hide"), readerCall("setLook", look)]) {
    assert.doesNotThrow(() => new Function("post", code));
    assert.match(code, /post\("result", JSON\.stringify\(/);
  }
});

test("the page call installs the reader once and leaves the page alone until asked", () => {
  const posted = [];
  const window = {};
  const context = vm.createContext({ window, post: (kind, json) => posted.push([kind, JSON.parse(json)]), document: { body: null }, location: { href: "https://a.example/" } });
  vm.runInContext(`(function(post){${readerCall("state")}})(post)`, context);
  const installed = window[Symbol.for("ardia.reader")];
  assert.ok(installed);
  vm.runInContext(`(function(post){${readerCall("state")}})(post)`, context);
  assert.equal(window[Symbol.for("ardia.reader")], installed);
  assert.deepEqual(posted.map(([kind, report]) => [kind, report.active]), [["result", false], ["result", false]]);
});

test("a page with no body offers no reader", () => {
  const posted = [];
  const window = {};
  const context = vm.createContext({ window, post: (kind, json) => posted.push(JSON.parse(json)), document: { body: null } });
  vm.runInContext(`(function(post){${readerCheckCall()}})(post)`, context);
  assert.equal(posted[0].readerable, false);
});

test("the text size, theme and width settings match the reader tokens", () => {
  assert.equal(READER_SIZE_NAMES.length, READER_SIZES.length);
  assert.deepEqual([...SETTING_SPECS.readerTextSize.values], [...READER_SIZE_NAMES]);
  assert.ok(READER_SIZE_NAMES.includes(SETTING_SPECS.readerTextSize.default));
  assert.deepEqual([...SETTING_SPECS.readerTheme.values], [...READER_THEMES]);
  assert.equal(SETTING_SPECS.readerTheme.default, "auto");
  assert.deepEqual([...SETTING_SPECS.readerWidth.values], [...READER_WIDTHS]);
  assert.equal(SETTING_SPECS.readerWidth.default, "medium");
  assert.match(READER_SHEET, /\.scroller\[data-theme=sepia\]/);
  assert.match(READER_SHEET, /\.bar\[data-theme=sepia\]/);
  assert.match(READER_SHEET, /max-width:var\(--width,65ch\)/);
});

function fakeDocument() {
  class Node {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.children = [];
      this.listeners = {};
      this.attributes = {};
      this.styles = {};
      this.style = { setProperty: (name, value) => (this.styles[name] = String(value)) };
      this.textContent = "";
      this.className = "";
    }
    append(...nodes) {
      this.children.push(...nodes);
    }
    setAttribute(name, value) {
      this.attributes[name] = String(value);
    }
    addEventListener(type, run) {
      (this.listeners[type] ||= []).push(run);
    }
    attachShadow() {
      return (this.shadow = new Node("#shadow"));
    }
    querySelectorAll() {
      return [];
    }
    querySelector() {
      return null;
    }
  }
  const all = (node) => [node, ...node.children.flatMap(all)];
  const document = { title: "A long read", body: null, createElement: (tag) => new Node(tag), importNode: (node) => node };
  return { document, all };
}

test("the reader page draws no look controls, and setLook applies theme and column width to the shadow DOM", () => {
  const { document, all } = fakeDocument();
  const window = {};
  class CSSStyleSheet {
    replaceSync(text) {
      this.text = text;
    }
  }
  const context = vm.createContext({ window, document, CSSStyleSheet, post() {}, location: { href: "https://a.example/long", hostname: "a.example" } });
  vm.runInContext(`(function(post){${readerCall("state")}})(post)`, context);
  const reader = window[Symbol.for("ardia.reader")];
  reader.build({ title: "A long read", textContent: "word ".repeat(2000), content: document.createElement("div") });
  reader.setLook({ theme: "sepia", size: 2, font: "serif", width: "wide" });
  assert.equal(reader.scroller.attributes["data-theme"], "sepia");
  assert.equal(reader.bar.attributes["data-theme"], "sepia");
  assert.equal(reader.scroller.styles["--width"], READER_COLUMN_WIDTHS.wide);
  reader.setLook({ theme: "invalid", size: 2, font: "serif", width: "constructor" });
  assert.equal(reader.scroller.attributes["data-theme"], "light");
  assert.equal(reader.scroller.styles["--width"], READER_COLUMN_WIDTHS.medium);
  reader.setLook({ theme: "sepia", size: 2, font: "serif", width: "wide" });
  const shadow = reader.host.shadow;
  const buttons = all(shadow).filter((node) => node.tagName === "BUTTON");
  assert.deepEqual(buttons.map((button) => button.attributes["aria-label"]), ["Close Reader (Esc)"]);
  for (const node of all(shadow)) for (const run of node.listeners.click || []) run({ target: node, preventDefault() {}, stopPropagation() {} });
  assert.deepEqual({ ...reader.look }, { theme: "sepia", size: 2, font: "serif", width: "wide" });
  assert.doesNotMatch(shadow.adoptedStyleSheets[0].text, /\.bar \.(small|large|serif|sans)/);
});
