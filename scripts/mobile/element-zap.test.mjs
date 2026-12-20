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
      window: {},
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
    assert.equal(sheets[1].cssRules[0], ".ad{display:none!important}");
    display = latest;
    const added = {};
    sheets.push(added);
    assert.equal(apply([".ad"]), 1);
    assert.equal(context.document.adoptedStyleSheets.length, 3);
    assert.equal(apply([]), 0);
    assert.deepEqual(context.document.adoptedStyleSheets, [original, added]);
    assert.equal(element.style.display, latest);
  });
}
