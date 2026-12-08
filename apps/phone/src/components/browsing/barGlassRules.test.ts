import assert from "node:assert/strict";
import { test } from "node:test";
import { contrastBetween, parseColor, toHex } from "../../lib/color.ts";
import { barTintCovers, barTintFor, barUsesSystemGlass, inkOnGlass, plusTint, UNTINTED } from "./barGlassRules.ts";

test("the bar draws iOS's own glass only in the redesign with the Glass interface style", () => {
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass"), true);
  assert.equal(barUsesSystemGlass(true, "redesigned", "classic"), false, "Classic keeps its solid fills");
  assert.equal(barUsesSystemGlass(false, "redesigned", "glass"), false, "Android and builds without the module keep their drawn glass");
  assert.equal(barUsesSystemGlass(true, "original", "glass"), false);
  assert.equal(barUsesSystemGlass(true, "material", "glass"), false);
});

const hue = (degrees: number) => {
  const channel = (offset: number) => {
    const k = (offset + degrees / 30) % 12;
    return 255 * (0.5 - 0.45 * Math.max(-1, Math.min(k - 3, 9 - k, 1)));
  };
  return toHex([channel(0), channel(8), channel(4)]);
};
const SWEEP = [...Array.from({ length: 24 }, (_, step) => hue(step * 15)), "#FFD60A", "#F7F5F0", "#000000", "#39FF14", "#0A84FF", "#8E8E93", "#B059EE", "#3B1F8C", "#0A3D2A", "#FF5A5F", "#FFFFFF"];
const LABEL = { light: "#000000", dark: "#FFFFFF" } as const;

const solid = (tint: string) => (tint.startsWith("#") ? tint.slice(0, 7) : tint);
const over = (tint: string, backdrop: string) => {
  const rgba = tint.startsWith("rgba") ? tint.slice(5, -1).split(",").map(Number) : [...parseColor(tint.slice(0, 7)).slice(0, 3), parseInt(tint.slice(7, 9), 16) / 255];
  const [r = 0, g = 0, b = 0, a = 1] = rgba;
  const [br, bg, bb] = parseColor(backdrop);
  return toHex([r * a + br * (1 - a), g * a + bg * (1 - a), b * a + bb * (1 - a)]);
};

test("+ tints only its glass: the Space's color at 15% in light, a deep, muted wash of it in dark", () => {
  const light = plusTint(true, false, "#B059EE", false);
  assert.ok(light.glass?.startsWith("rgba("));
  const dark = plusTint(true, false, "#B059EE", true);
  assert.match(dark.glass ?? "", /^#[0-9A-F]{8}$/i);
  assert.deepEqual(plusTint(false, false, "#B059EE", false), UNTINTED, "off is plain glass like the rest of the bar");
  assert.deepEqual(plusTint(true, true, "#B059EE", true), UNTINTED, "a neutral Space has no color to lend");
});

test("the glyph ink never depends on the tint: a tint is glass only, for every choice, part, mode and Space", () => {
  for (const choice of ["bar", "plus", "none"] as const)
    for (const part of ["plus", "side"] as const)
      for (const dark of [false, true])
        for (const color of SWEEP) assert.deepEqual(Object.keys(barTintFor(choice, part, false, color, dark)), ["glass"], `${choice} ${part} ${dark} ${color}`);
});

test("the bar's own label ink stays at 4.5:1 or better on the tinted glass across hues and extremes", () => {
  for (const color of SWEEP) {
    const light = plusTint(true, false, color, false).glass;
    const dark = plusTint(true, false, color, true).glass;
    assert.ok(light && dark);
    assert.ok(contrastBetween(LABEL.light, over(light, "#FFFFFF")) >= 4.5, `light ${color}`);
    assert.ok(contrastBetween(LABEL.dark, solid(dark)) >= 4.5, `dark ${color} -> ${dark}`);
    assert.ok(contrastBetween(LABEL.dark, over(dark, "#2C2C2E")) >= 4.5, `dark over glass ${color}`);
  }
});

test("ink on the glass follows the glass's own style once it reports one, and Incognito is always dark", () => {
  assert.equal(inkOnGlass(false, null, false), false);
  assert.equal(inkOnGlass(false, null, true), true);
  assert.equal(inkOnGlass(false, true, false), true);
  assert.equal(inkOnGlass(true, false, false), true);
});

test("Bar Tint: Whole Bar tints every control, New Tab Button only +, None nothing", () => {
  assert.equal(barTintCovers("bar", "plus"), true);
  assert.equal(barTintCovers("bar", "side"), true);
  assert.equal(barTintCovers("plus", "plus"), true);
  assert.equal(barTintCovers("plus", "side"), false);
  assert.equal(barTintCovers("none", "plus"), false);
  assert.equal(barTintCovers("none", "side"), false);
});

test("a tinted side control follows the + rule, and nothing is tinted outside the choice or for a neutral Space", () => {
  for (const dark of [false, true]) {
    for (const part of ["plus", "side"] as const) assert.deepEqual(barTintFor("bar", part, false, "#B059EE", dark), plusTint(true, false, "#B059EE", dark), `${part} ${dark}`);
    assert.deepEqual(barTintFor("plus", "plus", false, "#B059EE", dark), plusTint(true, false, "#B059EE", dark));
    assert.deepEqual(barTintFor("plus", "side", false, "#B059EE", dark), UNTINTED);
    assert.deepEqual(barTintFor("none", "plus", false, "#B059EE", dark), UNTINTED);
    assert.deepEqual(barTintFor("bar", "side", true, "#B059EE", dark), UNTINTED);
  }
});
