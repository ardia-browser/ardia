import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { contrastBetween, parseColor, toHex } from "../../lib/color.ts";
import { menuTint } from "../../lib/menuTint.ts";
import { compositeOver, inkContrastOverGray, PLATE_INK, READABLE_GLYPH, READABLE_TEXT } from "../../lib/readableInk.ts";
import {
  barGlassDarkOverride,
  barGlassTint,
  barTintCovers,
  barTintFor,
  barUsesSystemGlass,
  INCOGNITO_GLASS_TINT,
  inkOnGlass,
  isStandardGlassClarity,
  plusTint,
  UNTINTED,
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
  const load = (prefs: { interfaceStyle: "glass" | "classic"; glassClarity: number; barMatchesPage: boolean; barTint: "bar" | "plus" | "none" }, options: { native: boolean; themeDark: boolean; scope?: "bar" | "untinted" | null }) => {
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
      "./barGlassRules": { barGlassDarkOverride, barGlassTint, barUsesSystemGlass, inkOnGlass },
      "./barTint": {
        useBarTint: (part: "plus" | "side", incognito: boolean) =>
          incognito || options.scope === "untinted" ? UNTINTED : barTintFor(prefs.barTint, part, false, "#B059EE", options.themeDark),
      },
      "../ui": {
        ChromeSurface,
        floatingBarLayout: { control: 48, gap: 12 },
        SurfaceInkProvider,
        useDesign: () => "redesigned",
        useTheme: () => ({ dark: options.themeDark }),
      },
    };
    const module = { exports: {} as Record<string, unknown> };
    const localRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
    new Function("require", "module", "exports", "React", outputText)(localRequire, module, module.exports, react);
    return { mod: module.exports, SystemGlass, GlassGroup, ChromeSurface, SurfaceInkProvider };
  };

  const standard = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, barTint: "none" }, { native: true, themeDark: false });
  const barMergeTravel = standard.mod.barMergeTravel as (progress: number, reduceMotion?: boolean) => number;
  assert.equal(barMergeTravel(0, false), 0);
  assert.equal(barMergeTravel(1, false), 60);
  assert.equal(barMergeTravel(1.25, false), 60, "clamps spring overshoot");
  assert.equal(barMergeTravel(-0.2, false), 0);
  assert.equal(barMergeTravel(0.5, true), 0, "Reduce Motion disables horizontal collapse travel");
  assert.equal(barMergeTravel(1, true), 0);

  const BarGlass = standard.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> };
  const BarGlassGroup = standard.mod.BarGlassGroup as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> };

  const untintedByDefault = BarGlass({ testID: "floatingBarAddress", incognito: false, dark: false });
  assert.equal(untintedByDefault.props.tint, undefined, "None leaves BarGlass untinted");

  const wholeBar = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, barTint: "bar" }, { native: true, themeDark: false });
  const tintedAddress = (wholeBar.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarAddress", incognito: false, dark: false });
  assert.equal(tintedAddress.props.tint, barTintFor("bar", "side", false, "#B059EE", false).glass, "Whole Bar tints BarGlass");

  const startUntinted = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, barTint: "bar" }, { native: true, themeDark: false, scope: "untinted" });
  const startCircle = (startUntinted.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "startBarSettings", incognito: false, dark: false });
  assert.equal(startCircle.props.tint, undefined, "StartPage UntintedBar keeps BarGlass untinted even under Whole Bar");

  const incognitoEl = BarGlass({ testID: "floatingBarAddress", incognito: true, dark: false });
  assert.equal(incognitoEl.type, standard.SystemGlass);
  assert.equal(incognitoEl.props.tint, INCOGNITO_GLASS_TINT);
  assert.equal(incognitoEl.props.dark, true);

  const matchOff = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: false, barTint: "none" }, { native: true, themeDark: true });
  const lockedBar = (matchOff.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarTabs", incognito: false, dark: true });
  assert.equal(lockedBar.type, matchOff.SystemGlass);
  assert.equal(lockedBar.props.dark, true);
  const lockedGroup = (matchOff.mod.BarGlassGroup as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ incognito: false, dark: true, followsPageEdge: true, children: "x" });
  assert.equal(lockedGroup.type, matchOff.GlassGroup);
  assert.equal(lockedGroup.props.dark, true);

  const adaptiveGroup = BarGlassGroup({ incognito: false, dark: true, followsPageEdge: true, children: "x" });
  assert.equal(adaptiveGroup.type, standard.GlassGroup);
  assert.equal(adaptiveGroup.props.dark, undefined);

  const customClarity = load({ interfaceStyle: "glass", glassClarity: 0.2, barMatchesPage: true, barTint: "none" }, { native: true, themeDark: false });
  const fallbackEl = (customClarity.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarTabs", incognito: false, dark: false });
  assert.equal(fallbackEl.type, customClarity.ChromeSurface);
  assert.equal(fallbackEl.props.glassTint, null, "custom clarity BarGlass stays untinted under Bar Tint None");

  const customClarityBar = load({ interfaceStyle: "glass", glassClarity: 0.2, barMatchesPage: true, barTint: "bar" }, { native: true, themeDark: false });
  const fallbackBarEl = (customClarityBar.mod.BarGlass as (p: Record<string, unknown>) => { type: unknown; props: Record<string, unknown> })({ testID: "floatingBarTabs", incognito: false, dark: false });
  assert.equal(fallbackBarEl.props.glassTint, barTintFor("bar", "side", false, "#B059EE", false).glass, "custom clarity BarGlass takes Space tint under Whole Bar");

  const androidDark = load({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true, barTint: "plus" }, { native: false, themeDark: true });
  const androidPlusTint = (androidDark.mod.usePlusTint as (incognito: boolean) => { glass: string | null })(false);
  assert.equal(androidPlusTint.glass, barTintFor("plus", "plus", false, "#B059EE", true).glass, "Android dark mode keeps dark wash glass tint on +");
  assert.deepEqual(Object.keys(androidPlusTint), ["glass"]);
});

type RenderedNode = { type: unknown; props: Record<string, unknown> };

const renderTreeFind = (node: unknown, match: (el: RenderedNode) => boolean, out: RenderedNode[] = []): RenderedNode[] => {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const item of node) renderTreeFind(item, match, out);
    return out;
  }
  const el = node as RenderedNode;
  if (match(el)) out.push(el);
  const children = el.props?.children;
  if (typeof children === "function") {
    renderTreeFind((children as (arg: Record<string, unknown>) => unknown)({ onLongPress: () => undefined, screenReaderActions: [], chrome: { foreground: "#000000", notSecure: "#FF3B30" }, roles: { label: "#111111" } }), match, out);
  } else {
    renderTreeFind(children, match, out);
  }
  return out;
};

const styleEntries = (style: unknown): Record<string, unknown>[] => {
  if (!style) return [];
  if (Array.isArray(style)) return style.flatMap(styleEntries);
  return typeof style === "object" ? [style as Record<string, unknown>] : [];
};

const translateXOf = (style: unknown): number => {
  let total = 0;
  for (const entry of styleEntries(style)) {
    const transform = entry.transform;
    if (!Array.isArray(transform)) continue;
    for (const item of transform) {
      if (item && typeof item === "object" && "translateX" in item && typeof (item as { translateX: unknown }).translateX === "number") {
        total += (item as { translateX: number }).translateX;
      }
    }
  }
  return total;
};

const transpileCjs = (filePath: string) =>
  ts.transpileModule(readFileSync(filePath, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.React, target: ts.ScriptTarget.ES2022 },
  }).outputText;

const createTestReact = () => {
  const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]): RenderedNode => ({
    type,
    props: { ...(props ?? {}), ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }) },
  });
  return {
    Fragment: Symbol("Fragment"),
    createElement,
    useCallback: <T,>(fn: T) => fn,
    useEffect: () => undefined,
    useLayoutEffect: () => undefined,
    useMemo: <T,>(fn: () => T) => fn(),
    useRef: <T,>(initial: T) => ({ current: initial }),
    useState: <T,>(initial: T) => [initial, () => undefined] as const,
  };
};

test("FloatingBar separates collapse merge travel and search return travel onto nested Animated.View wrappers so transforms compose additively", () => {
  const floatingBarPath = resolve(BROWSING_DIR, "FloatingBar.tsx");
  const code = transpileCjs(floatingBarPath);
  const baseRequire = createRequire(floatingBarPath);

  const renderFloatingBar = (options: { reduceMotion: boolean; foldProgress: number; leadingReturnX: number; trailingReturnX: number }) => {
    const react = createTestReact();
    const Stub = (name: string) => Symbol(name);
    const AnimatedView = Stub("Animated.View");
    const gestureChain = () => {
      const chain: Record<string, (...args: unknown[]) => unknown> = {};
      for (const method of ["withTestId", "minDuration", "maxDuration", "maxDistance", "shouldCancelWhenOutside", "enabled", "onBegin", "onStart", "onFinalize", "onEnd", "onTouchesDown", "onTouchesUp", "onTouchesCancelled"]) {
        chain[method] = () => chain;
      }
      return chain;
    };
    const mocks: Record<string, unknown> = {
      react,
      "react-native": { Platform: { OS: "ios" }, Pressable: Stub("Pressable"), StyleSheet: { absoluteFill: { position: "absolute" }, create: <T,>(s: T) => s }, View: Stub("View") },
      "react-native-reanimated": {
        __esModule: true,
        default: { View: AnimatedView },
        runOnJS: (fn: unknown) => fn,
        useAnimatedProps: (fn: () => unknown) => fn(),
        useAnimatedStyle: (fn: () => unknown) => fn(),
        useSharedValue: <T,>(value: T) => ({ value }),
      },
      "react-native-gesture-handler": {
        Gesture: { LongPress: gestureChain, Tap: gestureChain, Manual: gestureChain, Race: () => ({}) },
        GestureDetector: Stub("GestureDetector"),
      },
      "../../state/search/store": { searchState: () => ({ open: false }) },
      "../../platform/lab": { markShownFrame: () => undefined },
      "../../state/browse/tabSwitch": { tabSwitchCuts: () => false },
      "../../state/browse/deckPull": {
        pageBarPreviewShown: { value: 0 },
        barReturnedToPage: () => undefined,
        deckPull: { cut: { value: false }, warm: { value: false }, barBack: { value: 0 }, shrink: { value: 0 }, stage: { value: 0 } },
      },
      "../../state/browse/store": { canCutDeckFromTap: () => false, cutDeckFromTabsTap: () => undefined, tabsPressedOnPhone: () => undefined, useBrowse: { getState: () => ({ surface: "browsing" }) } },
      "../../state/browse/deckTurn": { deckTurn: { phone: { value: 0 } } },
      "../ui/coverFocus": { focusForScreenReader: () => () => undefined },
      "../../state/search/standbyReveal": {
        IDLE_PLUS_TOUCH: {},
        isTouchRelease: () => false,
        NO_EARLY_REVEAL: {},
        plusTouchDown: (touch: unknown) => touch,
        plusTouchUp: (touch: unknown) => ({ touch, accepted: false }),
        pressWithReveal: (_reveal: unknown, run: () => void) => run(),
        revealStandbyOnPress: () => ({}),
        useStandbyLayout: () => ({}),
      },
      "../../state/tabs/store": { currentTabs: () => ({ selectedId: "t1" }) },
      "./barReturn": {
        useBarReturn: () => ({
          ids: { anchor: "a", face: "f", plusAnchor: "p", plusFace: "pf" },
          centreShown: true,
          sidesShown: true,
          plusShown: true,
          centreGlass: { shown: true, shownMs: 0 },
          sidesGlass: { shown: true, shownMs: 0 },
          plusGlass: { shown: true, shownMs: 0 },
          centreGlyphs: {},
          leadingGlyphs: {},
          trailingGlyphs: {},
          leading: { transform: [{ translateX: options.leadingReturnX }] },
          trailing: { transform: [{ translateX: options.trailingReturnX }] },
        }),
      },
      "./PlusSurface": { PlusSurface: Stub("PlusSurface"), usePlusSystemGlass: () => true },
      "./AddressFace": { AddressFace: Stub("AddressFace"), AddressLeaf: Stub("AddressLeaf"), DestinationFallbackLeaf: Stub("DestinationFallbackLeaf") },
      "./DownloadIndicator": { DownloadIndicator: Stub("DownloadIndicator") },
      "../../state/browse/destination": { destination: { id: { value: "" } }, destinationAddresses: { value: {} }, destinationLeafShows: () => false, destinationStandsIn: () => false },
      "../ui/UiFrameMark": { UiFrameMark: Stub("UiFrameMark"), uiFrameMarkStyle: {} },
      "./NotSecureLock": { NotSecureLock: Stub("NotSecureLock") },
      "../../state/app/haptics": { haptics: { barPress: () => undefined } },
      "./tabsMenu": { TabsMenuTrigger: Stub("TabsMenuTrigger") },
      "./addressMenu": { AddressMenuTrigger: Stub("AddressMenuTrigger"), BrowsingPlusMenuTrigger: Stub("BrowsingPlusMenuTrigger") },
      "../../state/search/omnibox": { display: () => ({ host: "example.com" }) },
      "../ui": {
        BarPlusGlyph: Stub("BarPlusGlyph"),
        capsule: (size: number) => size / 2,
        chromeLayout: { barCastsShadow: true, barSideInset: 16 },
        floatingBarLayout: { control: 48, gap: 12, menuSymbol: 18, siteIcon: 14, addressSpacing: 8, addressLead: 14 },
        LoadWash: Stub("LoadWash"),
        PlateInk: Stub("PlateInk"),
        PressInPlace: Stub("PressInPlace"),
        Symbol: Stub("Symbol"),
        useReduceMotion: () => options.reduceMotion,
        useWashTint: () => "rgba(0,0,0,0.08)",
      },
      "./barWords": { newTabLabel: () => "New Tab" },
      "./pageMenuOpener": { openPageMenuFrom: () => undefined },
      "../ui/IncognitoSpecs": { privateMark: {} },
      "../ui/PressInPlace": { PressedGlyph: Stub("PressedGlyph"), usePressTouch: () => ({ held: { value: 0 }, touch: {} }) },
      "../ui/motion": { glassFadeMs: 180 },
      "./HostPill": { useFoldGlyphs: () => ({}) },
      "../../state/search/searchTiming": { useGlassTrace: () => undefined },
      "./BottomBar": { TabStack: Stub("TabStack") },
      "../ui/FabricCatchUp": { FabricCatchUp: Stub("FabricCatchUp") },
      "../../state/browse/hooks": { useDeckOwnsBar: () => false, usePageInsecure: () => false },
      "../../lib/addressSecurity": { pageIsInsecure: () => false },
      "../../state/page/hooks": { usePageBusy: () => false },
      "./PagePull": { PullGhost: Stub("PullGhost"), PullGlyphs: Stub("PullGlyphs") },
      "../tabs/DeckBarGlyphs": { DeckLeadingGlyph: Stub("DeckLeadingGlyph"), PlusGlyph: Stub("PlusGlyph"), SearchTabsGlyph: Stub("SearchTabsGlyph"), SearchTabsGlyphs: Stub("SearchTabsGlyphs") },
      "../../lib/bottomBarSpan": { DUO_PLUS_ABOVE: 54 },
      "../../lib/sharedWords": { pageWords: { untitledTab: "Untitled" } },
      "./BarGlass": {
        BarGlass: Stub("BarGlass"),
        barMergeTravel: (progress: number, reduced = false) => (reduced ? 0 : Math.min(Math.max(progress, 0), 1) * 60),
        useBarSystemGlass: () => true,
        usePlusTint: () => ({ glass: null }),
      },
    };
    const module = { exports: {} as Record<string, unknown> };
    const localRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
    new Function("require", "module", "exports", "React", code)(localRequire, module, module.exports, react);
    const FloatingBar = module.exports.FloatingBar as (p: Record<string, unknown>) => RenderedNode;
    const tab = { id: "t1", url: "https://example.com", title: "Example", isPrivate: false, faviconUrl: null };
    return FloatingBar({
      tab,
      order: [tab],
      roles: {},
      dark: false,
      showsPlus: true,
      fold: { progress: { value: options.foldProgress }, glass: true },
      onTabs: () => undefined,
      onTabsMenu: () => undefined,
      onStep: () => undefined,
      onAddress: () => undefined,
      onPlus: () => undefined,
      onMore: () => undefined,
    });
  };

  const active = renderFloatingBar({ reduceMotion: false, foldProgress: 0.5, leadingReturnX: -18, trailingReturnX: 18 });
  const leading = renderTreeFind(active, (el) => el.props.testID === "floatingBarLeading")[0]!;
  const leadingMerge = renderTreeFind(leading, (el) => el.props.testID === "floatingBarLeadingMerge")[0]!;
  const trailing = renderTreeFind(active, (el) => el.props.testID === "floatingBarTrailing")[0]!;
  const trailingMerge = renderTreeFind(trailing, (el) => el.props.testID === "floatingBarTrailingMerge")[0]!;

  for (const node of [leading, leadingMerge, trailing, trailingMerge]) {
    const transformCount = styleEntries(node.props.style).filter((entry) => "transform" in entry).length;
    assert.equal(transformCount, 1, `${String(node.props.testID)} must carry exactly one transform style so Reanimated cannot overwrite a sibling transform`);
  }
  assert.equal(translateXOf(leading.props.style), -18);
  assert.equal(translateXOf(leadingMerge.props.style), 30);
  assert.equal(translateXOf(leading.props.style) + translateXOf(leadingMerge.props.style), 12);
  assert.equal(translateXOf(trailing.props.style), 18);
  assert.equal(translateXOf(trailingMerge.props.style), -30);
  assert.equal(translateXOf(trailing.props.style) + translateXOf(trailingMerge.props.style), -12);

  const reduced = renderFloatingBar({ reduceMotion: true, foldProgress: 0.5, leadingReturnX: -18, trailingReturnX: 18 });
  const reducedLeadingMerge = renderTreeFind(reduced, (el) => el.props.testID === "floatingBarLeadingMerge")[0]!;
  const reducedTrailingMerge = renderTreeFind(reduced, (el) => el.props.testID === "floatingBarTrailingMerge")[0]!;
  assert.equal(translateXOf(reducedLeadingMerge.props.style), 0);
  assert.equal(translateXOf(reducedTrailingMerge.props.style), 0);
});

test("PlusMenuButton on StartPage and DeckBottomBar applies Bar Tint through usePlusTint and PlusSurface and keeps the + glyph untinted", () => {
  const chromeButtonsPath = resolve(BROWSING_DIR, "../tabs/ChromeButtons.tsx");
  const barGlassPath = resolve(BROWSING_DIR, "BarGlass.tsx");
  const plusSurfacePath = resolve(BROWSING_DIR, "PlusSurface.tsx");
  const chromeCode = transpileCjs(chromeButtonsPath);
  const barGlassCode = transpileCjs(barGlassPath);
  const plusSurfaceCode = transpileCjs(plusSurfacePath);
  const chromeRequire = createRequire(chromeButtonsPath);
  const barGlassRequire = createRequire(barGlassPath);
  const plusSurfaceRequire = createRequire(plusSurfacePath);

  const renderPlusMenu = (options: { barTint: "bar" | "plus" | "none"; dark: boolean; native: boolean; incognito?: boolean; width: number; testID: string; isNeutral?: boolean; glassClarity?: number; barMatchesPage?: boolean; scope?: "bar" | "untinted" | null }) => {
    const react = createTestReact();
    const Stub = (name: string) => Symbol(name);
    const ChromeSurface = Stub("ChromeSurface");
    const SystemGlass = Stub("SystemGlass");
    const BarPlusGlyph = Stub("BarPlusGlyph");
    const SurfaceInkProvider = (p: { dark: boolean; children: unknown }) => ({ type: Stub("SurfaceInkProvider"), props: p });
    const PlateInk = (p: { children: (plate: { roles: { label: string } }) => unknown }) => p.children({ roles: { label: "#ECECEE" } });
    const MenuTrigger = (p: { children: (arg: { onLongPress: () => void }) => unknown }) => p.children({ onLongPress: () => undefined });
    const PressInPlaceNode = Stub("PressInPlace");
    const PressInPlace = (p: { children: unknown }) => ({ type: PressInPlaceNode, props: p });
    const PressedGlyph = (p: { children: unknown }) => ({ type: Stub("PressedGlyph"), props: p });

    const barGlassModule = { exports: {} as Record<string, unknown> };
    const prefs = { interfaceStyle: "glass" as const, glassClarity: options.glassClarity ?? 0.5, barMatchesPage: options.barMatchesPage ?? true, barTint: options.barTint };
    const profileLook = { isNeutral: options.isNeutral ?? false, tint: "#B059EE" };
    const barTintMocks = {
      useBarTint: (part: "plus" | "side", incognito: boolean) =>
        incognito || options.scope === "untinted" ? UNTINTED : barTintFor(options.barTint, part, profileLook.isNeutral, profileLook.tint, options.dark),
      usePlusMenuSpace: () => null,
    };
    const barGlassMocks: Record<string, unknown> = {
      react,
      "../../state/settings/store": { usePreferences: (selector: (p: typeof prefs) => unknown) => selector(prefs) },
      "../../platform/systemGlass": { GlassGroup: Stub("GlassGroup"), glassGroupIsNative: () => options.native, SystemGlass, systemGlassIsNative: () => options.native },
      "./barGlassRules": { barGlassDarkOverride, barGlassTint, barUsesSystemGlass, inkOnGlass },
      "./barTint": barTintMocks,
      "../ui": {
        ChromeSurface,
        floatingBarLayout: { control: 48, gap: 12 },
        SurfaceInkProvider,
        useDesign: () => "redesigned",
        useTheme: () => ({ dark: options.dark }),
      },
    };
    new Function("require", "module", "exports", "React", barGlassCode)(
      (specifier: string) => (specifier in barGlassMocks ? barGlassMocks[specifier] : barGlassRequire(specifier)),
      barGlassModule,
      barGlassModule.exports,
      react,
    );

    const plusSurfaceModule = { exports: {} as Record<string, unknown> };
    const plusSurfaceMocks: Record<string, unknown> = {
      react,
      "../../lib/profileLook": { lookGlassTint: () => "rgba(176,89,238,0.15)" },
      "../../platform/systemGlass": { SystemGlass },
      "../../state/settings/store": { usePreferences: (selector: (p: typeof prefs) => unknown) => selector(prefs) },
      "../ui": { ChromeSurface, SurfaceInkProvider, useProfileLook: () => profileLook, useTheme: () => ({ dark: options.dark }) },
      "./BarGlass": barGlassModule.exports,
      "./barGlassRules": { barGlassDarkOverride, barGlassTint, inkOnGlass, isStandardGlassClarity },
      "../../state/settings/preferences": { GLASS_CLARITY_STANDARD: 0.5 },
    };
    new Function("require", "module", "exports", "React", plusSurfaceCode)(
      (specifier: string) => (specifier in plusSurfaceMocks ? plusSurfaceMocks[specifier] : plusSurfaceRequire(specifier)),
      plusSurfaceModule,
      plusSurfaceModule.exports,
      react,
    );

    const chromeModule = { exports: {} as Record<string, unknown> };
    const chromeMocks: Record<string, unknown> = {
      react,
      "react-native": { StyleSheet: { create: <T,>(s: T) => s }, View: Stub("View") },
      "../../state/app/haptics": { haptics: { barPress: () => undefined } },
      "react-native-reanimated": { __esModule: true, default: { View: Stub("Animated.View") }, useAnimatedStyle: (fn: () => unknown) => fn() },
      "../../state/browse/store": { newIncognitoTab: () => undefined, newRegularTab: () => undefined, newTab: () => undefined, reopenLastClosed: () => undefined },
      "../../state/browse/tabMenus": { menuOpenedHaptic: () => undefined },
      "../../state/tabs/hooks": { useCanReopen: () => false, useIncognito: () => options.incognito ?? false },
      "../../lib/sharedWords": { actionWords: { newTab: "New Tab", newIncognitoTab: "New Incognito Tab" }, incognitoWords: { closeIncognitoTabs: "Close Incognito Tabs" } },
      "../ui": {
        BarPlusGlyph,
        capsule: (size: number) => size / 2,
        controlSize: { bar: 44 },
        iconRoles: { newTab: "plus" },
        PlateInk,
        PlateSymbol: Stub("PlateSymbol"),
        PlateSystemGlyph: Stub("PlateSystemGlyph"),
        PressInPlace,
        startLayout: { circleGlyph: 18 },
      },
      "../ui/MenuTrigger": { MenuTrigger },
      "../ui/PressInPlace": { PressedGlyph },
      "../browsing/ChromeGlass": { ChromeGlass: Stub("ChromeGlass") },
      "../browsing/PlusSurface": plusSurfaceModule.exports,
      "../browsing/BarGlass": barGlassModule.exports,
      "../browsing/barTint": barTintMocks,
    };
    new Function("require", "module", "exports", "React", chromeCode)(
      (specifier: string) => (specifier in chromeMocks ? chromeMocks[specifier] : chromeRequire(specifier)),
      chromeModule,
      chromeModule.exports,
      react,
    );
    const PlusMenuButton = chromeModule.exports.PlusMenuButton as (p: Record<string, unknown>) => RenderedNode;
    const expand = (node: unknown): unknown => {
      if (!node || typeof node !== "object") return node;
      if (Array.isArray(node)) return node.map(expand);
      const el = node as RenderedNode;
      if (typeof el.type === "function") return expand((el.type as (p: Record<string, unknown>) => unknown)(el.props));
      return { ...el, props: { ...el.props, children: expand(el.props.children) } };
    };
    const tree = expand(PlusMenuButton({ width: options.width, label: "New Tab", testID: options.testID, dark: options.dark, incognito: options.incognito ?? false, place: {} }));
    const press = renderTreeFind(tree, (el) => el.type === PressInPlaceNode)[0]!;
    const surface = renderTreeFind(tree, (el) => el.type === SystemGlass || el.type === ChromeSurface)[0]!;
    const glyph = renderTreeFind(surface, (el) => el.type === BarPlusGlyph)[0]!;
    return { press, surface, glyph, SystemGlass, ChromeSurface };
  };

  for (const site of [{ testID: "startBarPlus", width: 120, scope: "untinted" as const }, { testID: "deckBarPlus", width: 44, scope: "bar" as const }]) {
    const offLight = renderPlusMenu({ ...site, barTint: "none", dark: false, native: true });
    assert.equal(offLight.press.props.scales, false, `${site.testID} disables press scale squish on PlusMenuButton`);
    assert.equal(offLight.surface.type, offLight.SystemGlass);
    assert.equal(offLight.surface.props.tint, undefined, `${site.testID} None leaves native glass untinted`);
    assert.equal(offLight.surface.props.dark, false, `${site.testID} locks light appearance on Start/Deck`);
    assert.equal(offLight.glyph.props.color, "#ECECEE");

    const offDark = renderPlusMenu({ ...site, barTint: "none", dark: true, native: true });
    assert.equal(offDark.surface.type, offDark.SystemGlass);
    assert.equal(offDark.surface.props.tint, undefined, `${site.testID} None dark leaves native glass untinted`);
    assert.equal(offDark.surface.props.dark, true, `${site.testID} locks dark appearance on Start/Deck`);
    assert.equal(offDark.glyph.props.color, "#ECECEE");

    const expectedLightTint = site.scope === "untinted" ? undefined : plusTint(true, false, "#B059EE", false).glass;
    const expectedDarkTint = site.scope === "untinted" ? undefined : plusTint(true, false, "#B059EE", true).glass;

    const onLight = renderPlusMenu({ ...site, barTint: "plus", dark: false, native: true });
    assert.equal(onLight.surface.type, onLight.SystemGlass);
    assert.equal(onLight.surface.props.tint, expectedLightTint);
    assert.equal(onLight.glyph.props.color, "#ECECEE");

    const onDarkNative = renderPlusMenu({ ...site, barTint: "bar", dark: true, native: true });
    assert.equal(onDarkNative.surface.type, onDarkNative.SystemGlass);
    assert.equal(onDarkNative.surface.props.tint, expectedDarkTint);
    assert.equal(onDarkNative.glyph.props.color, "#ECECEE", `${site.testID} dark mode never tints the + glyph`);

    const onDarkDrawn = renderPlusMenu({ ...site, barTint: "plus", dark: true, native: false });
    assert.equal(onDarkDrawn.surface.type, onDarkDrawn.ChromeSurface);
    assert.equal(onDarkDrawn.surface.props.glassTint, site.scope === "untinted" ? null : plusTint(true, false, "#B059EE", true).glass);
    assert.equal(onDarkDrawn.glyph.props.color, "#ECECEE");

    const customClarity = renderPlusMenu({ ...site, barTint: "plus", dark: false, native: true, glassClarity: 0.2 });
    assert.equal(customClarity.surface.type, customClarity.ChromeSurface, `${site.testID} falls back to ChromeSurface at custom glass clarity`);
    assert.equal(customClarity.surface.props.glassTint, site.scope === "untinted" ? null : plusTint(true, false, "#B059EE", false).glass);

    const incognito = renderPlusMenu({ ...site, barTint: "bar", dark: true, native: true, incognito: true });
    assert.equal(incognito.surface.type, incognito.SystemGlass);
    assert.equal(incognito.surface.props.tint, INCOGNITO_GLASS_TINT);
    assert.equal(incognito.surface.props.dark, true);
    assert.equal(incognito.glyph.props.color, "#ECECEE");
  }
});

test("MenuTrigger NativeTrigger aligns the lifted + wash with previewDark even for a near-white Space whose app theme reads light", () => {
  const triggerPath = resolve(BROWSING_DIR, "../ui/MenuTrigger.tsx");
  const code = transpileCjs(triggerPath);
  const baseRequire = createRequire(triggerPath);
  const ContextMenuView = Symbol("ContextMenuView");
  const react = createTestReact();
  const mocks: Record<string, unknown> = {
    react,
    "react-native": { findNodeHandle: () => null, Platform: { OS: "ios" }, useColorScheme: () => "light", View: Symbol("View") },
    "@ardia/phone-native": { actionSheet: async () => null, ContextMenuView, nativeMenusAvailable: () => ({ contextMenu: true, actionSheet: true }), settingsUI: { spaceMenuSymbol: () => null } },
    "./sfSymbolNames": { menuSfName: () => undefined },
    "./coverFocus": { handFocusOver: () => undefined },
    "./focusReturn": { useFocusReturn: () => () => () => undefined },
    "./Menu": { FloatingMenu: Symbol("FloatingMenu"), isSubmenu: () => false, useMenuFloor: () => null, useMenuFrost: () => null },
    "./theme": { useTheme: () => ({ dark: false }) },
    "../../lib/menuTint": { menuTint },
    "../../lib/sharedWords": { dismissWords: { cancel: "Cancel" } },
  };
  const mod = { exports: {} as Record<string, unknown> };
  new Function("require", "module", "exports", "React", code)((s: string) => (s in mocks ? mocks[s] : baseRequire(s)), mod, mod.exports, react);
  const MenuTrigger = mod.exports.MenuTrigger as (p: Record<string, unknown>) => RenderedNode;
  const expand = (node: unknown): unknown => {
    if (!node || typeof node !== "object") return node;
    const el = node as RenderedNode;
    if (typeof el.type === "function") return expand((el.type as (p: Record<string, unknown>) => unknown)(el.props));
    return el;
  };

  const nearWhiteDarkGlass = expand(MenuTrigger({ items: [{ label: "New Incognito Tab", onPress: () => undefined }], spaceTint: "#F7F5F0", previewDark: true, children: () => null })) as RenderedNode;
  assert.equal(nearWhiteDarkGlass.type, ContextMenuView);
  const appearance = nearWhiteDarkGlass.props.appearance as { dark: boolean; accent?: string; wash?: string };
  assert.equal(appearance.wash, menuTint("#F7F5F0", true).wash, "white + glyph over dark glass gets the dark wash instead of a light wash");
  assert.ok(contrastBetween("#FFFFFF", solid(appearance.wash!)) >= 4.5, "white + glyph clears 4.5:1 against the dark wash for a near-white Space");

  const incognito = expand(MenuTrigger({ items: [{ label: "New Tab", onPress: () => undefined }], privately: true, spaceTint: "#B059EE", previewDark: true, children: () => null })) as RenderedNode;
  const incognitoAppearance = incognito.props.appearance as { accent?: string; wash?: string };
  assert.equal(incognitoAppearance.accent, undefined, "Incognito never passes a Space accent");
  assert.equal(incognitoAppearance.wash, undefined, "Incognito never passes a Space wash");
});
