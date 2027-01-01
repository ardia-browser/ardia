import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const source = readFileSync(new URL("../src/main/java/com/ardia/phone/PageScrollScripts.kt", import.meta.url), "utf8");
const raw = (name) => source.match(new RegExp(`const val ${name} = """(.*?)"""`))[1];
const script = (name) => raw(name).replace("${PUT}", raw("PUT")).replaceAll("ARDIA_SCROLL_Y", "0");

function page(style, { attributeApplies = true } = {}) {
  const measured = [];
  let attribute = style;
  let current = style ?? "";
  const set = (value) => {
    attribute = value;
    if (attributeApplies || value === null) current = value ?? "";
  };
  const bar = {
    getAttribute: () => attribute,
    setAttribute: (_, value) => set(value),
    removeAttribute: () => set(null),
    style: {
      setProperty: (name, value, priority) => (attribute = current = `${current}${name}:${value} !${priority};`),
      get cssText() {
        return current;
      },
      set cssText(value) {
        attribute = current = value;
      },
    },
  };
  const root = { ...bar, scrollTop: 0, querySelectorAll: () => [bar] };
  const context = vm.createContext({
    document: { documentElement: root, scrollingElement: root },
    getComputedStyle: () => ({
      position: "fixed",
      get opacity() {
        measured.push(current);
        return "1";
      },
    }),
  });
  context.window = context;
  return { run: (name) => vm.runInContext(script(name), context), measured, style: () => current, attribute: () => attribute };
}

for (const style of [null, "transition:all .3s;"]) {
  test(`an element hidden twice gets its own style back (${style})`, () => {
    const { run, style: now, attribute } = page(style);
    assert.equal(run("MARK"), 1);
    run("HIDE_FIXED");
    run("HIDE_FIXED");
    assert.match(now(), /opacity:0/);
    run("SHOW_FIXED");
    assert.equal(now(), style ?? "");
    assert.equal(attribute(), style);
  });
}

test("a page whose policy ignores style attributes still gets its elements back", () => {
  const { run, style: now } = page("top:0;", { attributeApplies: false });
  run("MARK");
  run("HIDE_FIXED");
  run("SCROLL");
  run("SHOW_FIXED");
  assert.equal(now(), "top:0;");
});

test("an element that animates is shown at once, so the page's bottom bar is measured as it was", () => {
  const { run, measured } = page("transition:all .3s;");
  run("MARK");
  run("HIDE_FIXED");
  run("SHOW_FIXED");
  assert.deepEqual(measured, ["transition:all .3s;transition:none !important;"]);
});
