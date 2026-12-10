import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { contrastBetween } from "../../lib/color.ts";
import { compositeOver, inkContrastOverGray, PLATE_INK, READABLE_GLYPH, READABLE_TEXT } from "../../lib/readableInk.ts";
import {
  barGlassDarkOverride,
  barGlassTint,
  barUsesSystemGlass,
  DARK_BAR_GLASS,
  INCOGNITO_GLASS_TINT,
  inkOnGlass,
  isStandardGlassClarity,
  PLUS_GLYPH_CONTRAST,
  plusTint,
} from "./barGlassRules.ts";

const BROWSING_DIR = dirname(fileURLToPath(import.meta.url));

const contrastOnBackdrop = (veil: string, ink: string, backdrop: string) => {
  const seen = compositeOver(veil, backdrop);
  const gray = (parseInt(seen.slice(1, 3), 16) * 0.2126 + parseInt(seen.slice(3, 5), 16) * 0.7152 + parseInt(seen.slice(5, 7), 16) * 0.0722) / 255;
  return inkContrastOverGray(ink, gray);
};

test("the bar draws iOS's own glass only in the redesign with Glass interface style at standard clarity", () => {
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass"), true);
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass", 0.5), true);
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass", 0), false, "custom frosted clarity falls back to LiquidGlassSurface");
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass", 0.25), false);
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass", 0.8), false);
  assert.equal(barUsesSystemGlass(true, "redesigned", "glass", 1), false, "custom clear clarity falls back to LiquidGlassSurface");
  assert.equal(isStandardGlassClarity(0.5), true);
  assert.equal(isStandardGlassClarity(0.49), false);
  assert.equal(barUsesSystemGlass(true, "redesigned", "classic"), false, "Classic keeps its solid fills");
  assert.equal(barUsesSystemGlass(false, "redesigned", "glass"), false, "Android and builds without the module keep their drawn glass");
  assert.equal(barUsesSystemGlass(true, "original", "glass"), false);
  assert.equal(barUsesSystemGlass(true, "material", "glass"), false);
});

test("Incognito native glass carries a dark translucent tint that keeps white glyphs and text WCAG-legible over white pages", () => {
  for (const backdrop of ["#FFFFFF", "#E5E5EA", "#808080", "#000000"]) {
    const contrast = contrastOnBackdrop(INCOGNITO_GLASS_TINT, PLATE_INK.onDark, backdrop);
    assert.ok(contrast >= READABLE_TEXT, `Incognito on ${backdrop}: ${contrast.toFixed(2)}:1 must clear ${READABLE_TEXT}:1`);
    assert.ok(contrast >= READABLE_GLYPH, `Incognito on ${backdrop}: ${contrast.toFixed(2)}:1 must clear ${READABLE_GLYPH}:1`);
  }
  assert.equal(barGlassTint(true, undefined), INCOGNITO_GLASS_TINT);
  assert.equal(barGlassTint(true, null, "rgba(176,89,238,0.15)"), INCOGNITO_GLASS_TINT);
  assert.equal(barGlassTint(true, "rgba(176,89,238,0.15)"), INCOGNITO_GLASS_TINT);
  assert.equal(barGlassTint(false, null, "rgba(176,89,238,0.15)"), undefined);
  assert.equal(barGlassTint(false, undefined, "rgba(176,89,238,0.15)"), "rgba(176,89,238,0.15)");
  assert.equal(barGlassTint(false, "rgba(176,89,238,0.15)"), "rgba(176,89,238,0.15)");
});

test("in light mode + tints its glass with the Space's color while Tint New Tab Button is on", () => {
  const light = plusTint(true, false, "#B059EE", false, true);
  assert.ok(light.glass);
  assert.equal(light.glyph, null);
  assert.deepEqual(plusTint(false, false, "#B059EE", false, true), { glass: null, glyph: null }, "off is plain glass like the rest of the bar");
  assert.deepEqual(plusTint(true, true, "#B059EE", false, true), { glass: null, glyph: null }, "a neutral Space has no color to lend");
});

test("on native iOS glass in dark mode the glass stays neutral and the + glyph takes the Space's color, lifted to clear 3:1", () => {
  for (const color of ["#B059EE", "#3B1F8C", "#0A3D2A", "#FF5A5F"]) {
    const dark = plusTint(true, false, color, true, true);
    assert.equal(dark.glass, null);
    assert.ok(dark.glyph);
    assert.ok(contrastBetween(DARK_BAR_GLASS, dark.glyph) >= PLUS_GLYPH_CONTRAST, `${color} -> ${dark.glyph}`);
  }
  assert.deepEqual(plusTint(false, false, "#B059EE", true, true), { glass: null, glyph: null });
});

test("on Android and drawn-glass fallback toggling dark mode keeps the + Space glass tint instead of dropping it", () => {
  for (const color of ["#B059EE", "#3B1F8C", "#0A3D2A", "#FF5A5F"]) {
    const light = plusTint(true, false, color, false, false);
    const dark = plusTint(true, false, color, true, false);
    assert.ok(light.glass, `${color} light glass tint`);
    assert.equal(dark.glass, light.glass, `${color} dark mode preserves glass tint on Android Glass`);
    assert.equal(dark.glyph, null);
  }
  assert.deepEqual(plusTint(false, false, "#B059EE", true, false), { glass: null, glyph: null });
  assert.deepEqual(plusTint(true, true, "#B059EE", true, false), { glass: null, glyph: null });
});

test("Match Bar to Page off locks native glass and ink to light or dark; on adapts via glassDark; Incognito always stays dark", () => {
  assert.equal(barGlassDarkOverride(false, false, false, true), false);
  assert.equal(barGlassDarkOverride(false, false, undefined, true), true);
  assert.equal(barGlassDarkOverride(false, true, true, false), undefined);
  assert.equal(barGlassDarkOverride(true, true, false, false), true);
  assert.equal(barGlassDarkOverride(true, false, false, false), true);

  assert.equal(inkOnGlass(false, null, false, undefined), false);
  assert.equal(inkOnGlass(false, null, true, undefined), true);
  assert.equal(inkOnGlass(false, true, false, undefined), true);
  assert.equal(inkOnGlass(false, true, false, false), false, "locked light ink ignores page glassDark when Match Bar to Page is off");
  assert.equal(inkOnGlass(false, false, true, true), true, "locked dark ink ignores page glassDark when Match Bar to Page is off");
  assert.equal(inkOnGlass(true, false, false, false), true, "Incognito ink is always dark");
});

test("BarGlass wires Match Bar to Page, Glass Clarity fallback, Incognito tint, and Reduce Motion collapse merge", () => {
  const source = readFileSync(resolve(BROWSING_DIR, "BarGlass.tsx"), "utf8");
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.React, target: ts.ScriptTarget.ES2022 },
  });
  const baseRequire = createRequire(resolve(BROWSING_DIR, "BarGlass.tsx"));
  const load = (prefs: { interfaceStyle: "glass" | "classic"; glassClarity: number; barMatchesPage: boolean; tintsNewTabButton: boolean }, options: { native: boolean; themeDark: boolean }) => {
    const SystemGlass = Symbol("SystemGlass");
    const GlassGroup = Symbol("GlassGroup");
    const ChromeSurface = Symbol("ChromeSurface");
    const SurfaceInkProvider = Symbol("SurfaceInkProvider");
    const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]) => ({
      type,
      props: { ...(props ?? {}), ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }) },
    });
    const react = {
      Fragment: Symbol("Fragment"),
      createElement,
      useState: <T,>(initial: T) => [initial, () => undefined] as const,
    };
    const mocks: Record<string, unknown> = {
      react,
      "../../state/settings/store": { usePreferences: (selector: (p: typeof prefs) => unknown) => selector(prefs) },
      "../../platform/systemGlass": { GlassGroup, glassGroupIsNative: () => options.native, SystemGlass, systemGlassIsNative: () => options.native },
      "./barGlassRules": { barGlassDarkOverride, barGlassTint, barUsesSystemGlass, inkOnGlass, plusTint },
      "../ui": {
        ChromeSurface,
        floatingBarLayout: { control: 48, gap: 12 },
        SurfaceInkProvider,
        useDesign: () => "redesigned",
        useProfileLook: () => ({ isNeutral: false, tint: "#B059EE" }),
        useTheme: () => ({ dark: options.themeDark }),
      },
    };
    const module = { exports: {} as Record<string, unknown> };
    const localRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
    new Function("require", "module", "exports", "React", outputText)(localRequire, module, module.exports, react);
    return { mod: module.exports, SystemGlass, GlassGroup, ChromeSurface, SurfaceInkProvider };
  };

  const standard = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, tintsNewTabButton: true }, { native: true, themeDark: false });
  const barMergeTravel = standard.mod.barMergeTravel as (progress: number, reduceMotion?: boolean) => number;
  assert.equal(barMergeTravel(0, false), 0);
  assert.equal(barMergeTravel(1, false), 60);
  assert.equal(barMergeTravel(1.25, false), 60, "clamps spring overshoot");
  assert.equal(barMergeTravel(-0.2, false), 0);
  assert.equal(barMergeTravel(0.5, true), 0, "Reduce Motion disables horizontal collapse travel");
  assert.equal(barMergeTravel(1, true), 0);

  const BarGlass = standard.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> };
  const BarGlassGroup = standard.mod.BarGlassGroup as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> };

  const incognitoEl = BarGlass({ testID: "floatingBarAddress", incognito: true, dark: false });
  assert.equal(incognitoEl.type, standard.SystemGlass);
  assert.equal(incognitoEl.props.tint, INCOGNITO_GLASS_TINT);
  assert.equal(incognitoEl.props.dark, true);

  const matchOff = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: false, tintsNewTabButton: true }, { native: true, themeDark: true });
  const lockedBar = (matchOff.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarTabs", incognito: false, dark: true });
  assert.equal(lockedBar.type, matchOff.SystemGlass);
  assert.equal(lockedBar.props.dark, true);
  const lockedGroup = (matchOff.mod.BarGlassGroup as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ incognito: false, dark: true, followsPageEdge: true, children: "x" });
  assert.equal(lockedGroup.type, matchOff.GlassGroup);
  assert.equal(lockedGroup.props.dark, true);

  const adaptiveGroup = BarGlassGroup({ incognito: false, dark: true, followsPageEdge: true, children: "x" });
  assert.equal(adaptiveGroup.type, standard.GlassGroup);
  assert.equal(adaptiveGroup.props.dark, undefined);

  const customClarity = load({ interfaceStyle: "glass", glassClarity: 0.2, barMatchesPage: true, tintsNewTabButton: true }, { native: true, themeDark: false });
  const fallbackEl = (customClarity.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarTabs", incognito: false, dark: false });
  assert.equal(fallbackEl.type, customClarity.ChromeSurface);

  const androidDark = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, tintsNewTabButton: true }, { native: false, themeDark: true });
  const androidPlusTint = (androidDark.mod.usePlusTint as (incognito: boolean, dark?: boolean) => { glass: string | null; glyph: string | null })(false, true);
  assert.ok(androidPlusTint.glass, "Android dark mode keeps glass tint on +");
  assert.equal(androidPlusTint.glyph, null);
});
