import assert from "node:assert/strict";
import { test } from "node:test";
import { contrastBetween } from "../../lib/color.ts";
import { barTintCovers, barTintFor, barUsesSystemGlass, DARK_BAR_GLASS, inkOnGlass, PLUS_GLYPH_CONTRAST, plusTint, UNTINTED } from "./barGlassRules.ts";

test("the bar draws iOS's own glass only in the redesign with the Glass interface style", () => {
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass"), true);
  assert.equal(barUsesSystemGlass(true, "redesigned", "classic"), false, "Classic keeps its solid fills");
  assert.equal(barUsesSystemGlass(false, "redesigned", "glass"), false, "Android and builds without the module keep their drawn glass");
  assert.equal(barUsesSystemGlass(true, "original", "glass"), false);
  assert.equal(barUsesSystemGlass(true, "material", "glass"), false);
});

test("in light mode + tints its glass with the Space's color while it is tinted", () => {
  const light = plusTint(true, false, "#B059EE", false);
  assert.ok(light.glass);
  assert.equal(light.glyph, null);
  assert.deepEqual(plusTint(false, false, "#B059EE", false), { glass: null, glyph: null }, "off is plain glass like the rest of the bar");
  assert.deepEqual(plusTint(true, true, "#B059EE", false), { glass: null, glyph: null }, "a neutral Space has no color to lend");
});

test("in dark mode the glass stays neutral and the + glyph takes the Space's color, lifted to clear 3:1", () => {
  for (const color of ["#B059EE", "#3B1F8C", "#0A3D2A", "#FF5A5F"]) {
    const dark = plusTint(true, false, color, true);
    assert.equal(dark.glass, null);
    assert.ok(dark.glyph);
    assert.ok(contrastBetween(DARK_BAR_GLASS, dark.glyph) >= PLUS_GLYPH_CONTRAST, `${color} -> ${dark.glyph}`);
  }
  assert.deepEqual(plusTint(false, false, "#B059EE", true), { glass: null, glyph: null });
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

test("a tinted side control follows the + rules: glass in light, a glyph at 3:1 in dark, nothing for a neutral Space", () => {
  for (const dark of [false, true]) {
    for (const part of ["plus", "side"] as const) assert.deepEqual(barTintFor("bar", part, false, "#B059EE", dark, true), plusTint(true, false, "#B059EE", dark), `${part} ${dark}`);
    assert.deepEqual(barTintFor("plus", "side", false, "#B059EE", dark, true), UNTINTED);
    assert.deepEqual(barTintFor("none", "plus", false, "#B059EE", dark, true), UNTINTED);
    assert.deepEqual(barTintFor("bar", "side", true, "#B059EE", dark, true), UNTINTED);
  }
  const side = barTintFor("bar", "side", false, "#0A3D2A", true, true);
  assert.ok(side.glyph && contrastBetween(DARK_BAR_GLASS, side.glyph) >= PLUS_GLYPH_CONTRAST);
});

test("drawn glass takes no glyph color, since its glyphs keep the drawn bar's ink", () => {
  for (const dark of [false, true]) assert.equal(barTintFor("bar", "side", false, "#B059EE", dark, false).glyph, null);
  assert.ok(barTintFor("bar", "plus", false, "#B059EE", false, false).glass);
});
