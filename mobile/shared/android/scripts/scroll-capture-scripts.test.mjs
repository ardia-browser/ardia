import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const source = readFileSync(new URL("../src/main/java/com/ardia/phone/PageScrollScripts.kt", import.meta.url), "utf8");
const raw = (name) => source.match(new RegExp(`const val ${name} = """(.*?)"""`))[1];
const script = (name) => raw(name).replace("${PUT}", raw("PUT")).replace("${BACK}", raw("BACK")).replaceAll("ARDIA_SCROLL_Y", "0");
const parse = (text) => new Map((text ?? "").split(";").filter(Boolean).map((rule) => [rule.split(":")[0], rule.slice(rule.indexOf(":") + 1)]));

function element(written, position, attributeApplies) {
  let attribute = written;
  let rules = parse(written);
  let read = true;
  const text = () => [...rules].map(([name, value]) => `${name}:${value};`).join("");
  const own = (change) => {
    change();
    read = false;
  };
  const self = {
    position,
    getAttribute() {
      if (!read) attribute = text();
      read = true;
      return attribute;
    },
    setAttribute(_, value) {
      attribute = value;
      read = true;
      if (attributeApplies) rules = parse(value);
    },
    removeAttribute() {
      attribute = read ? null : "";
      read = true;
      rules = new Map();
    },
    style: {
      setProperty: (name, value, priority) =>
        own(() => {
          if (name === "transition-property" && rules.get("transition")?.startsWith("var(")) rules.delete("transition");
          rules.set(name, priority ? `${value} !${priority}` : value);
        }),
      removeProperty: (name) => own(() => rules.delete(name)),
      getPropertyValue: (name) => (rules.get(name) ?? "").replace(" !important", ""),
      getPropertyPriority: (name) => (rules.get(name)?.endsWith("!important") ? "important" : ""),
      get cssText() {
        return text();
      },
      set cssText(value) {
        own(() => (rules = parse(value)));
      },
    },
  };
  return self;
}

function page(attribute, { position = "fixed", attributeApplies = true } = {}) {
  const measured = [];
  const bar = element(attribute, position, attributeApplies);
  const root = Object.assign(element(null, "static", attributeApplies), { scrollTop: 0, querySelectorAll: () => [bar] });
  const context = vm.createContext({
    document: { documentElement: root, scrollingElement: root },
    getComputedStyle: (of) => ({
      position: of.position,
      get clipPath() {
        measured.push(of.style.cssText);
        return "none";
      },
    }),
  });
  context.window = context;
  const run = (name) => vm.runInContext(script(name), context);
  assert.equal(run("MARK"), 1);
  return { run, measured, bar, root, hidden: () => bar.style.getPropertyValue("clip-path") === "inset(50%)" };
}

for (const attribute of [null, "top:0;", "clip-path:circle(9px);transition-property:all;", "transition:var(--t);"]) {
  test(`an element hidden in several pieces gets its own style back (${attribute})`, () => {
    const { run, bar, hidden } = page(attribute);
    assert.deepEqual([run("HIDE_FIXED"), run("HIDE_FIXED")], [1, 0]);
    assert.ok(hidden());
    assert.equal(run("SHOW_FIXED"), 1);
    assert.equal(bar.getAttribute(), attribute);
    assert.equal(bar.style.cssText, attribute ?? "");
  });
}

test("a header that becomes fixed on the way down is hidden, and shown again where it is part of the page", () => {
  const { run, bar, hidden } = page("top:0;", { position: "static" });
  assert.equal(run("HIDE_FIXED"), 0);
  bar.position = "fixed";
  assert.equal(run("HIDE_FIXED"), 1);
  assert.ok(hidden());
  bar.position = "static";
  assert.equal(run("HIDE_FIXED"), 1);
  assert.equal(bar.getAttribute(), "top:0;");
  assert.equal(run("SHOW_FIXED"), 0);
});

test("what the page changes on a hidden element stays, and an element it shows again is hidden again", () => {
  const { run, bar, hidden } = page(null);
  run("HIDE_FIXED");
  bar.style.cssText = "top:9px;";
  assert.equal(run("HIDE_FIXED"), 1);
  assert.ok(hidden());
  run("SHOW_FIXED");
  assert.equal(bar.style.cssText, "top:9px;");
});

test("a popup that fades in during the capture stays hidden in every piece and ends as the page left it", () => {
  const { run, bar, hidden } = page("opacity:0;");
  run("HIDE_FIXED");
  for (const opacity of ["0.4", "1"]) {
    bar.style.setProperty("opacity", opacity);
    assert.ok(hidden());
    assert.equal(run("HIDE_FIXED"), 0);
  }
  run("SHOW_FIXED");
  assert.equal(bar.style.cssText, "opacity:1;");
});

test("a clip the page sets meanwhile is hidden again and kept", () => {
  const { run, bar, hidden } = page(null);
  run("HIDE_FIXED");
  bar.style.setProperty("clip-path", "circle(1px)");
  assert.equal(run("HIDE_FIXED"), 1);
  assert.ok(hidden());
  run("SHOW_FIXED");
  assert.equal(bar.style.cssText, "clip-path:circle(1px);");
});

test("a page whose policy ignores style attributes gets its elements and its root back", () => {
  const { run, bar, root } = page("top:0;", { attributeApplies: false });
  root.style.cssText = "scroll-behavior:smooth;";
  run("SCROLL");
  assert.equal(root.style.cssText, "scroll-behavior:smooth;");
  run("HIDE_FIXED");
  run("SHOW_FIXED");
  assert.equal(root.style.cssText, "scroll-behavior:smooth;");
  assert.equal(bar.style.cssText, "top:0;");
});

test("an element that animates is shown at once, so the page's bottom bar is measured as it was", () => {
  const { run, measured } = page("transition-property:all;");
  run("HIDE_FIXED");
  run("SHOW_FIXED");
  assert.deepEqual(measured, ["transition-property:none !important;"]);
});
