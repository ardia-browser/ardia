import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../apps/android/app/src/main/kotlin/com/ardia/android/browse/ElementZap.kt", import.meta.url), "utf8");
const hide = source.split('private fun hide(selectors: List<String>, target: String?): String = """')[1].split('"""')[0];

const evalHide = (selectors, context, target = null) =>
  runInNewContext(
    hide
      .replace("${jsArray(selectors)}", JSON.stringify(selectors))
      .replace('${target?.let { ", ${jsString(it)}" }.orEmpty()}', target === null ? "" : `, ${JSON.stringify(target)}`),
    context,
  );

for (const latest of ["grid", "flex !important", "", "none", "none !important"]) {
  test("fallback removal preserves page display " + JSON.stringify(latest), () => {
    let display = "grid";
    const element = {
      style: {
        get display() { return display; },
        setProperty() { assert.fail("fallback wrote to the page's inline declaration"); },
        removeProperty() { assert.fail("fallback removed a page declaration"); },
      },
      querySelectorAll: () => [],
    };
    const original = {};
    const context = {
      window: {
        getComputedStyle: () => ({
          display: display === "flex !important" ? "flex" : "none",
          opacity: "0",
          visibility: "hidden",
          pointerEvents: "none",
        }),
      },
      document: {
        documentElement: {},
        adoptedStyleSheets: [original],
        querySelector: () => element,
        querySelectorAll: () => [element],
        getElementById: () => ({ remove() {} }),
      },
      CSSStyleSheet: class {
        replaceSync(css) { this.cssRules = css.split("\n").filter(Boolean); }
      },
    };
    assert.equal(evalHide([".ad"], context), 1);
    const sheets = context.document.adoptedStyleSheets;
    assert.equal(sheets.length, 2);
    assert.equal(sheets[1].cssRules[0], ".ad{display:none!important;visibility:hidden!important;opacity:0!important;pointer-events:none!important}");
    assert.equal(sheets[1].cssRules[1], ".ad *{visibility:hidden!important;pointer-events:none!important}");
    display = latest;
    const added = {};
    sheets.push(added);
    assert.equal(evalHide([".ad"], context), 1);
    assert.equal(context.document.adoptedStyleSheets.length, 3);
    context.window.getComputedStyle = () => ({ display: "flex", opacity: "1", visibility: "hidden", pointerEvents: "none" });
    assert.equal(evalHide([".ad"], context), -1);
    assert.equal(evalHide([], context), 0);
    assert.deepEqual(context.document.adoptedStyleSheets, [original, added]);
    assert.equal(element.style.display, latest);
  });
}

test("stopping the picker removes an active dissolve canvas", () => {
  const picker = source.split('val picker: String = """')[1].split('"""')[0].replaceAll("$MARKER", "picker");
  const window = { addEventListener() {} };
  runInNewContext(picker, { window });
  let removed = false;
  window.picker.particles = { remove() { removed = true; } };
  window.picker.stop();
  assert.equal(removed, true);
  assert.equal(window.picker.particles, null);
});

test("a parsed rule is not an acknowledgement when inline declarations keep a match visible", () => {
  const style = { sheet: { cssRules: [{}, {}] } };
  const blocked = { display: "flex", opacity: "1", visibility: "hidden", pointerEvents: "none", querySelectorAll: () => [] };
  const hidden = { display: "none", opacity: "1", visibility: "visible", pointerEvents: "auto", querySelectorAll: () => [] };
  const context = {
    window: { getComputedStyle: element => element },
    document: {
      documentElement: {},
      getElementById: () => style,
      querySelector: () => hidden,
      querySelectorAll: () => [hidden, blocked],
    },
  };
  assert.equal(evalHide([".ad"], context), -1);
  context.document.querySelectorAll = () => [{ display: "contents", opacity: "0", visibility: "hidden", pointerEvents: "none", querySelectorAll: () => [] }];
  assert.equal(evalHide([".ad"], context), -1);
  context.document.querySelectorAll = () => [hidden, hidden];
  assert.equal(evalHide([".ad"], context), 1);
});

test("concealed subtree rejects interactive or visible descendants", () => {
  const style = { sheet: { cssRules: [{}, {}] } };
  const interactiveChild = { display: "block", visibility: "hidden", pointerEvents: "auto" };
  const visibleChild = { display: "block", visibility: "visible", pointerEvents: "none" };
  const inertChild = { display: "block", visibility: "hidden", pointerEvents: "none" };
  const hiddenWrapper = { display: "none", visibility: "hidden", pointerEvents: "none", children: [visibleChild] };
  let children = [interactiveChild];
  const container = {
    display: "flex",
    opacity: "0",
    visibility: "hidden",
    pointerEvents: "none",
    get children() {
      return children;
    },
  };
  const context = {
    window: { getComputedStyle: element => element },
    document: {
      documentElement: {},
      getElementById: () => style,
      querySelector: () => container,
      querySelectorAll: () => [container],
    },
  };
  assert.equal(evalHide([".ad"], context, ".ad"), -1);
  children = [visibleChild];
  assert.equal(evalHide([".ad"], context, ".ad"), -1);
  children = [inertChild];
  assert.equal(evalHide([".ad"], context, ".ad"), 1);
  children = [hiddenWrapper];
  assert.equal(evalHide([".ad"], context, ".ad"), 1);
});

test("hideSelection checks only the newly selected selector while keeping older rules", () => {
  const style = { sheet: { cssRules: [{}, {}, {}, {}] } };
  const brokenOld = { display: "flex", opacity: "1", visibility: "visible", pointerEvents: "auto", querySelectorAll: () => [] };
  const hiddenNew = { display: "none", opacity: "1", visibility: "visible", pointerEvents: "auto", querySelectorAll: () => [] };
  const context = {
    window: { getComputedStyle: element => element },
    document: {
      documentElement: {},
      getElementById: () => style,
      querySelector: s => (s === ".old" ? brokenOld : hiddenNew),
      querySelectorAll: s => (s === ".new" ? [hiddenNew] : [brokenOld, hiddenNew]),
    },
  };
  assert.equal(evalHide([".old", ".new"], context, ".new"), 2);
  assert.equal(evalHide([".old", ".new"], context, ".old"), -1);
});
