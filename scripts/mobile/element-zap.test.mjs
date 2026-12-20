import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../apps/android/app/src/main/kotlin/com/ardia/android/browse/ElementZap.kt", import.meta.url), "utf8");
const hide = source.split('fun hide(selectors: List<String>): String = """')[1].split('"""')[0];

for (const latest of ["grid", "flex !important", "", "none", "none !important"]) {
  test("fallback removal preserves page display " + JSON.stringify(latest), () => {
    let display = "grid";
    const element = {
      style: {
        get display() { return display; },
        setProperty() { assert.fail("fallback wrote to the page's inline declaration"); },
        removeProperty() { assert.fail("fallback removed a page declaration"); },
      },
    };
    const original = {};
    const context = {
      window: {
        getComputedStyle: () => ({
          display: display === "flex !important" ? "flex" : "none",
          opacity: "0",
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
        replaceSync(css) { this.cssRules = [css]; }
      },
    };
    const apply = selectors => runInNewContext(hide.replace("${jsArray(selectors)}", JSON.stringify(selectors)), context);
    assert.equal(apply([".ad"]), 1);
    const sheets = context.document.adoptedStyleSheets;
    assert.equal(sheets.length, 2);
    assert.equal(sheets[1].cssRules[0], ".ad{display:none!important;visibility:hidden!important;opacity:0!important;pointer-events:none!important}");
    display = latest;
    const added = {};
    sheets.push(added);
    assert.equal(apply([".ad"]), 1);
    assert.equal(context.document.adoptedStyleSheets.length, 3);
    context.window.getComputedStyle = () => ({ display: "flex", opacity: "1", pointerEvents: "auto" });
    assert.equal(apply([".ad"]), -1);
    assert.equal(apply([]), 0);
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
  const style = { sheet: { cssRules: [{}] } };
  const blocked = { display: "flex", opacity: "1", pointerEvents: "auto" };
  const hidden = { display: "none", opacity: "1", pointerEvents: "auto" };
  const context = {
    window: { getComputedStyle: element => element },
    document: {
      documentElement: {},
      getElementById: () => style,
      querySelector: () => hidden,
      querySelectorAll: () => [hidden, blocked],
    },
  };
  const script = hide.replace("${jsArray(selectors)}", '[".ad"]');
  assert.equal(runInNewContext(script, context), -1);
  context.document.querySelectorAll = () => [{ display: "contents", opacity: "0", pointerEvents: "none" }];
  assert.equal(runInNewContext(script, context), -1);
  context.document.querySelectorAll = () => [hidden, hidden];
  assert.equal(runInNewContext(script, context), 1);
});
