import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { compositeOver, inkContrastOverGray, PLATE_INK, READABLE_GLYPH, READABLE_TEXT } from "../../lib/readableInk.ts";
import { barGlassDarkOverride, barGlassTint, barUsesSystemGlass, INCOGNITO_GLASS_TINT, inkOnGlass } from "./barGlassRules.ts";
import { CARRIED_FADE_MS, carriedFadeMs, carriedTravel, chromeUsesSystemGlass, systemGlassRadius } from "./chromeGlassRules.ts";

const BROWSING_DIR = dirname(fileURLToPath(import.meta.url));

type RenderedNode = { type: unknown; props: Record<string, unknown> };

const transpileCjs = (filePath: string) =>
  ts.transpileModule(readFileSync(filePath, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.React, target: ts.ScriptTarget.ES2022 },
  }).outputText;

const findNodes = (node: unknown, match: (el: RenderedNode) => boolean, out: RenderedNode[] = []): RenderedNode[] => {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const item of node) findNodes(item, match, out);
    return out;
  }
  const el = node as RenderedNode;
  if (match(el)) out.push(el);
  const children = el.props?.children;
  if (typeof children === "function") {
    findNodes((children as (arg: Record<string, unknown>) => unknown)({ onPress: () => undefined, onLongPress: () => undefined, roles: { label: "#111111" }, chrome: { foreground: "#111111", secondary: "#666666" }, dark: false }), match, out);
  } else {
    findNodes(children, match, out);
  }
  return out;
};

const expandTree = (node: unknown): unknown => {
  if (!node || typeof node !== "object") return node;
  if (Array.isArray(node)) return node.map(expandTree);
  const el = node as RenderedNode;
  if (typeof el.type === "function") return expandTree((el.type as (p: Record<string, unknown>) => unknown)(el.props));
  return { ...el, props: { ...el.props, children: expandTree(el.props.children) } };
};

const contrastOnBackdrop = (veil: string, ink: string, backdrop: string) => {
  const seen = compositeOver(veil, backdrop);
  const gray = (parseInt(seen.slice(1, 3), 16) * 0.2126 + parseInt(seen.slice(3, 5), 16) * 0.7152 + parseInt(seen.slice(5, 7), 16) * 0.0722) / 255;
  return inkContrastOverGray(ink, gray);
};

test("deck, start, Reader, mini player and Duo chrome draw iOS's own glass only at standard clarity in redesigned Glass style", () => {
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass"), true);
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0.5), true);
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0), false, "frosted clarity falls back to ChromeSurface");
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0.25), false);
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0.8), false);
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 1), false, "clear clarity falls back to ChromeSurface");
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "classic", 0.5), false, "Classic keeps its solid fills");
  assert.equal(chromeUsesSystemGlass(false, "redesigned", "glass", 0.5), false, "Android and builds without the module keep their drawn glass");
  assert.equal(chromeUsesSystemGlass(true, "material", "glass", 0.5), false, "Material You never draws iOS SystemGlass");
  assert.equal(chromeUsesSystemGlass(true, "original", "glass", 0.5), false);
});

test("a preview of a style shows that style's glass at standard clarity and falls back for custom clarity or Classic", () => {
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "classic", 0.5, "glass"), true, "the Glass picture is glass while Classic is chosen");
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0.5, "classic"), false, "the Classic picture is solid while Glass is chosen");
  assert.equal(chromeUsesSystemGlass(true, "redesigned", "glass", 0.2, "glass"), false, "custom clarity falls back in previews too");
  assert.equal(chromeUsesSystemGlass(false, "redesigned", "classic", 0.5, "glass"), false, "Android never uses SystemGlass in previews");
});

test("only rounded rectangles give the glass a radius; circles and capsules use the system's capsule", () => {
  assert.equal(systemGlassRadius("rounded", 14), 14);
  assert.equal(systemGlassRadius("capsule", 24), undefined);
  assert.equal(systemGlassRadius("circle", 24), undefined);
});

test("content carried on glass fades with it, instantly under Reduce Motion unless it asks to keep fading", () => {
  assert.equal(carriedFadeMs(150, false, false), 150);
  assert.equal(carriedFadeMs(undefined, false, false), CARRIED_FADE_MS);
  assert.equal(carriedFadeMs(150, true, false), 0);
  assert.equal(carriedFadeMs(150, true, true), 150);
});

test("carried glass travels its full distance while hidden and none once shown", () => {
  assert.equal(carriedTravel(0, 8), 8);
  assert.equal(carriedTravel(1, 8), 0);
  assert.equal(carriedTravel(0.5, 8), 4);
  assert.equal(carriedTravel(-1, 8), 8);
  assert.equal(carriedTravel(2, 8), 0);
});

test("ChromeGlass enforces Incognito WCAG contrast, locks light/dark appearance, falls back on custom clarity/Classic/Android, and preserves tints", () => {
  const chromeGlassPath = resolve(BROWSING_DIR, "ChromeGlass.tsx");
  const code = transpileCjs(chromeGlassPath);
  const baseRequire = createRequire(chromeGlassPath);

  const loadChromeGlass = (
    prefs: { interfaceStyle: "glass" | "classic"; glassClarity: number; barMatchesPage: boolean },
    options: { native: boolean; design?: "redesigned" | "material" | "original"; themeDark: boolean; reducedMotion?: boolean },
  ) => {
    const SystemGlass = Symbol("SystemGlass");
    const ChromeSurface = Symbol("ChromeSurface");
    const SurfaceInkProvider = Symbol("SurfaceInkProvider");
    const AnimatedView = Symbol("Animated.View");
    const effects: (() => (() => void) | void)[] = [];
    const cancelled: unknown[] = [];
    const timingCalls: { to: number; config: Record<string, unknown> }[] = [];
    const refs: { current: unknown }[] = [];
    const sharedValues: { value: unknown }[] = [];
    let refCursor = 0;
    let sharedCursor = 0;
    const ReduceMotion = { System: "system", Always: "always", Never: "never" };
    const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]): RenderedNode => ({
      type,
      props: { ...(props ?? {}), ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }) },
    });
    const react = {
      Fragment: Symbol("Fragment"),
      createElement,
      useEffect: (fn: () => (() => void) | void) => {
        effects.push(fn);
      },
      useRef: <T,>(initial: T) => {
        const idx = refCursor++;
        if (!refs[idx]) refs[idx] = { current: initial };
        return refs[idx] as { current: T };
      },
      useState: <T,>(initial: T) => [initial, () => undefined] as const,
    };
    const mocks: Record<string, unknown> = {
      react,
      "react-native": { StyleSheet: { create: <T,>(s: T) => s } },
      "react-native-reanimated": {
        __esModule: true,
        default: { View: AnimatedView },
        cancelAnimation: (v: unknown) => {
          cancelled.push(v);
        },
        Easing: { out: () => () => 0, in: () => () => 0, quad: () => 0 },
        ReduceMotion,
        runOnJS: (fn: unknown) => fn,
        useAnimatedStyle: (fn: () => unknown) => fn(),
        useReducedMotion: () => options.reducedMotion ?? false,
        useSharedValue: <T,>(value: T) => {
          const idx = sharedCursor++;
          if (!sharedValues[idx]) sharedValues[idx] = { value };
          return sharedValues[idx] as { value: T };
        },
        withTiming: (to: number, cfg: Record<string, unknown>, cb?: (finished: boolean) => void) => {
          timingCalls.push({ to, config: cfg });
          cb?.(true);
          return to;
        },
      },
      "../../state/settings/store": { usePreferences: (selector: (p: typeof prefs) => unknown) => selector(prefs) },
      "../../platform/systemGlass": { SystemGlass, systemGlassIsNative: () => options.native },
      "./barGlassRules": { barGlassDarkOverride, barGlassTint, inkOnGlass },
      "./chromeGlassRules": { carriedFadeMs, carriedTravel, chromeUsesSystemGlass, systemGlassRadius },
      "../ui": {
        ChromeSurface,
        SurfaceInkProvider,
        useDesign: () => options.design ?? "redesigned",
        useTheme: () => ({ dark: options.themeDark }),
      },
    };
    const module = { exports: {} as Record<string, unknown> };
    const localRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
    new Function("require", "module", "exports", "React", code)(localRequire, module, module.exports, react);
    const renderOnly = (props: Record<string, unknown>) => {
      refCursor = 0;
      sharedCursor = 0;
      effects.length = 0;
      return expandTree((module.exports.ChromeGlass as (p: Record<string, unknown>) => RenderedNode)(props));
    };
    return {
      ChromeGlass: (props: Record<string, unknown>) => {
        const tree = renderOnly(props);
        for (const run of effects) run();
        return tree;
      },
      renderOnly,
      flushEffects: () => {
        for (const run of effects) run();
      },
      SystemGlass,
      ChromeSurface,
      SurfaceInkProvider,
      AnimatedView,
      ReduceMotion,
      cancelled,
      timingCalls,
    };
  };

  const nativeLightSystem = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false });

  const incognitoTree = nativeLightSystem.ChromeGlass({ testID: "deckBarIncognito", shape: "circle", cornerRadius: 24, incognito: true, dark: false });
  const incognitoGlass = findNodes(incognitoTree, (el) => el.type === nativeLightSystem.SystemGlass)[0]!;
  const incognitoInk = findNodes(incognitoTree, (el) => el.type === nativeLightSystem.SurfaceInkProvider)[0]!;
  assert.equal(incognitoGlass.props.incognito, true);
  assert.equal(incognitoGlass.props.dark, true);
  assert.equal(incognitoGlass.props.tint, INCOGNITO_GLASS_TINT);
  assert.equal(incognitoGlass.props.radius, undefined);
  assert.equal(incognitoInk.props.dark, true);
  for (const backdrop of ["#FFFFFF", "#E5E5EA", "#808080", "#1C1D22", "#000000"]) {
    const contrast = contrastOnBackdrop(INCOGNITO_GLASS_TINT, PLATE_INK.onDark, backdrop);
    assert.ok(contrast >= READABLE_TEXT, `ChromeGlass Incognito contrast over ${backdrop} is ${contrast.toFixed(2)}:1`);
    assert.ok(contrast >= READABLE_GLYPH);
  }

  const readerDarkOnLightSystem = nativeLightSystem.ChromeGlass({ testID: "readerDone", shape: "capsule", cornerRadius: 20, dark: true });
  const readerGlass = findNodes(readerDarkOnLightSystem, (el) => el.type === nativeLightSystem.SystemGlass)[0]!;
  const readerInk = findNodes(readerDarkOnLightSystem, (el) => el.type === nativeLightSystem.SurfaceInkProvider)[0]!;
  assert.equal(readerGlass.props.dark, true, "dark Reader button locks dark glass even on a light phone");
  assert.equal(readerInk.props.dark, true, "dark Reader button gets light ink even on a light phone");

  const roundedTile = nativeLightSystem.ChromeGlass({ testID: "duoSidebarTile", shape: "rounded", cornerRadius: 14, dark: false });
  const roundedGlass = findNodes(roundedTile, (el) => el.type === nativeLightSystem.SystemGlass)[0]!;
  assert.equal(roundedGlass.props.radius, 14);
  assert.equal(roundedGlass.props.dark, false);

  const nativeDarkSystem = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: true });
  const previewLightOnDark = nativeDarkSystem.ChromeGlass({ testID: "previewAddress", shape: "capsule", cornerRadius: 20, dark: false });
  const previewGlass = findNodes(previewLightOnDark, (el) => el.type === nativeDarkSystem.SystemGlass)[0]!;
  const previewInk = findNodes(previewLightOnDark, (el) => el.type === nativeDarkSystem.SurfaceInkProvider)[0]!;
  assert.equal(previewGlass.props.dark, false, "light Appearance preview locks light glass over a dark phone");
  assert.equal(previewInk.props.dark, false);

  const customClarity = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.2, barMatchesPage: true }, { native: true, themeDark: false });
  const clarityFallback = customClarity.ChromeGlass({ testID: "deckSearchTabs", shape: "capsule", cornerRadius: 24, dark: false, tint: "rgba(176,89,238,0.15)" });
  const claritySurface = findNodes(clarityFallback, (el) => el.type === customClarity.ChromeSurface)[0]!;
  assert.equal(claritySurface.props.glassTint, "rgba(176,89,238,0.15)", "custom clarity falls back to ChromeSurface and preserves string tint");

  const classicMode = loadChromeGlass({ interfaceStyle: "classic", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false });
  const classicFallback = classicMode.ChromeGlass({ testID: "deckSwitcherGlass", shape: "capsule", cornerRadius: 20, dark: false, tint: null });
  const classicSurface = findNodes(classicFallback, (el) => el.type === classicMode.ChromeSurface)[0]!;
  assert.equal(classicSurface.props.glassTint, null);

  const androidMode = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: false, themeDark: true });
  const androidFallback = androidMode.ChromeGlass({ testID: "miniPlayerPlate", shape: "capsule", cornerRadius: 28, dark: true, tint: "rgba(176,89,238,0.15)" });
  const androidSurface = findNodes(androidFallback, (el) => el.type === androidMode.ChromeSurface)[0]!;
  assert.equal(androidSurface.props.glassTint, "rgba(176,89,238,0.15)", "Android falls back cleanly to ChromeSurface with tint intact");

  const materialMode = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: false, design: "material", themeDark: false });
  const materialFallback = materialMode.ChromeGlass({ testID: "deckBarIncognito", shape: "circle", cornerRadius: 24, dark: false });
  assert.equal(findNodes(materialFallback, (el) => el.type === materialMode.ChromeSurface).length, 1);

  const settledEvents: boolean[] = [];
  const reducedMotion = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false, reducedMotion: true });
  const shownCard = reducedMotion.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: true,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: false,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => settledEvents.push(event.nativeEvent.shown),
  });
  const travels = findNodes(shownCard, (el) => el.type === reducedMotion.AnimatedView)[0]!;
  const travelStyles = Array.isArray(travels.props.style) ? travels.props.style : [travels.props.style];
  const transform = travelStyles.find((entry) => entry && typeof entry === "object" && "transform" in (entry as Record<string, unknown>)) as { transform: { translateY: number }[] } | undefined;
  assert.equal(transform?.transform[0]?.translateY, 0, "Reduce Motion removes carried vertical travel");
  assert.equal(settledEvents.length, 0, "initial mount does not fire spurious onShownEnd");

  reducedMotion.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: false,
    shownMs: 150,
    shownTravel: 8,
    fadesWithReduceMotion: false,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => settledEvents.push(event.nativeEvent.shown),
  });
  assert.deepEqual(settledEvents, [false], "zero-duration Reduce Motion hide settles immediately so MiniPlayer can unmount");

  const entranceEvents: boolean[] = [];
  const entering = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false, reducedMotion: false });
  const initialTree = entering.renderOnly({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: true,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => entranceEvents.push(event.nativeEvent.shown),
  });
  const initialAnimated = findNodes(initialTree, (el) => el.type === entering.AnimatedView);
  const readStyleProp = (el: RenderedNode, key: string) => {
    const list = Array.isArray(el.props.style) ? el.props.style : [el.props.style];
    const found = list.find((entry) => entry && typeof entry === "object" && key in (entry as Record<string, unknown>)) as Record<string, unknown> | undefined;
    return found?.[key];
  };
  assert.equal((readStyleProp(initialAnimated[0]!, "transform") as { translateY: number }[])[0]?.translateY, 8, "initial visible mount starts displaced by shownTravel");
  assert.equal(readStyleProp(initialAnimated[1]!, "opacity"), 0, "initial visible mount starts carried content at opacity 0");

  entering.flushEffects();
  assert.equal(entering.timingCalls.length, 2, "initial visible mount runs both travel and carried opacity animations");
  for (const call of entering.timingCalls) {
    assert.equal(call.to, 1);
    assert.equal(call.config.duration, 180);
    assert.equal(call.config.reduceMotion, entering.ReduceMotion.Never);
  }
  assert.equal(entranceEvents.length, 0, "initial visible mount entrance does not emit spurious onShownEnd");

  const settledTree = entering.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: true,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => entranceEvents.push(event.nativeEvent.shown),
  });
  const settledAnimated = findNodes(settledTree, (el) => el.type === entering.AnimatedView);
  assert.equal((readStyleProp(settledAnimated[0]!, "transform") as { translateY: number }[])[0]?.translateY, 0);
  assert.equal(readStyleProp(settledAnimated[1]!, "opacity"), 1);
  assert.equal(entering.timingCalls.length, 2, "steady re-render with unchanged shown does not restart entrance");
  assert.equal(entranceEvents.length, 0);

  entering.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: false,
    shownMs: 150,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => entranceEvents.push(event.nativeEvent.shown),
  });
  assert.equal(entering.timingCalls.length, 4);
  assert.equal(entering.timingCalls[2]?.to, 0);
  assert.equal(entering.timingCalls[2]?.config.duration, 150);
  assert.equal(entering.timingCalls[2]?.config.reduceMotion, entering.ReduceMotion.Never);
  assert.equal(entering.timingCalls[3]?.to, 0);
  assert.equal(entering.timingCalls[3]?.config.duration, 150);
  assert.equal(entering.timingCalls[3]?.config.reduceMotion, entering.ReduceMotion.Never);
  assert.deepEqual(entranceEvents, [false], "subsequent hide transition emits onShownEnd");

  const reducedFadeEvents: boolean[] = [];
  const reducedFade = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false, reducedMotion: true });
  reducedFade.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: true,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => reducedFadeEvents.push(event.nativeEvent.shown),
  });
  assert.equal(reducedFade.timingCalls.length, 1, "under Reduce Motion only fadesWithReduceMotion carried content calls withTiming while travel settles synchronously");
  assert.equal(reducedFade.timingCalls[0]?.to, 1);
  assert.equal(reducedFade.timingCalls[0]?.config.duration, 180);
  assert.equal(reducedFade.timingCalls[0]?.config.reduceMotion, reducedFade.ReduceMotion.Never, "passes ReduceMotion.Never so Reanimated animates requested Reduce Motion fades");
  assert.equal(reducedFadeEvents.length, 0, "initial mount under Reduce Motion still suppresses onShownEnd");

  const hiddenMountEvents: boolean[] = [];
  const hiddenMount = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false, reducedMotion: false });
  hiddenMount.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: false,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => hiddenMountEvents.push(event.nativeEvent.shown),
  });
  assert.equal(hiddenMount.timingCalls.length, 0, "mounting hidden does not trigger entrance animation");
  assert.equal(hiddenMountEvents.length, 0);
  hiddenMount.ChromeGlass({
    testID: "miniPlayerPlate",
    shape: "capsule",
    cornerRadius: 28,
    dark: false,
    carriesContent: true,
    shown: true,
    shownMs: 180,
    shownTravel: 8,
    fadesWithReduceMotion: true,
    onShownEnd: (event: { nativeEvent: { shown: boolean } }) => hiddenMountEvents.push(event.nativeEvent.shown),
  });
  assert.equal(hiddenMount.timingCalls.length, 2);
  assert.deepEqual(hiddenMountEvents, [true], "transitioning from hidden to shown emits onShownEnd(true)");

  const staticBar = loadChromeGlass({ interfaceStyle: "glass", glassClarity: 0.5, barMatchesPage: true }, { native: true, themeDark: false, reducedMotion: false });
  const staticTree = staticBar.ChromeGlass({ testID: "deckBarIncognito", shape: "circle", cornerRadius: 24, dark: false, shown: true, shownMs: 180 });
  assert.equal(findNodes(staticTree, (el) => el.type === staticBar.AnimatedView).length, 0, "static bars without carriesContent render no carried fade wrapper");
  assert.equal(staticBar.timingCalls.length, 0);
});

test("OverlayCancelButton uses dark-tinted clear SystemGlass at standard clarity, falls back on custom clarity/Classic/Android, and disables scale squish", () => {
  const lookViewsPath = resolve(BROWSING_DIR, "../ui/LookViews.tsx");
  const code = transpileCjs(lookViewsPath);
  const baseRequire = createRequire(lookViewsPath);

  const renderCancel = (prefs: { interfaceStyle: "glass" | "classic"; glassClarity: number }, native: boolean) => {
    const SystemGlass = Symbol("SystemGlass");
    const ChromeFrost = Symbol("ChromeFrost");
    const Pressable = Symbol("Pressable");
    const View = Symbol("View");
    const pressStyleCalls: Record<string, unknown>[] = [];
    const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]): RenderedNode => ({
      type,
      props: { ...(props ?? {}), ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }) },
    });
    const react = {
      Fragment: Symbol("Fragment"),
      createContext: <T,>(v: T) => ({ Provider: Symbol("Provider"), _default: v }),
      createElement,
      useContext: () => null,
      useEffect: () => undefined,
      useState: <T,>(initial: T) => [initial, () => undefined] as const,
    };
    const mocks: Record<string, unknown> = {
      react,
      "react-native": { Platform: { OS: native ? "ios" : "android" }, Pressable, StyleSheet: { absoluteFill: {}, create: <T,>(s: T) => s }, View },
      "@ardia/phone-native": { DeckBackdrop: Symbol("DeckBackdrop"), Frost: Symbol("Frost"), FrostSource: Symbol("FrostSource"), Glass: Symbol("Glass"), GlassBackdrop: Symbol("GlassBackdrop"), glassIsNative: () => false, INCOGNITO_LOOK: "incognito", lookIsNative: () => false, ProfileBackdrop: Symbol("ProfileBackdrop") },
      "react-native-reanimated": { __esModule: true, default: { View: Symbol("Animated.View") }, Easing: { out: () => () => 0, in: () => () => 0, quad: () => 0 }, runOnJS: (fn: unknown) => fn, useAnimatedStyle: () => ({}), useReducedMotion: () => false, useSharedValue: (v: unknown) => ({ value: v }), withTiming: (v: unknown) => v },
      "react-native-safe-area-context": { useSafeAreaInsets: () => ({ top: 47, right: 0, bottom: 34, left: 0 }) },
      "../../lib/profileLook": { backdropStops: () => [], lookGlassTint: () => undefined, nativeLookColors: () => ({}), windowTintStops: () => ["#fff"] },
      "./Backdrop": { Backdrop: Symbol("Backdrop") },
      "./fadePlate": { nativePlateShown: (s: boolean) => s, plateLatchAfter: (l: boolean) => l, plateLatchAfterFade: (s: boolean) => s },
      "../../state/settings/appearance": { useChromeStyle: () => prefs.interfaceStyle, useGlassClarity: () => prefs.glassClarity },
      "../../state/tabs/hooks": { useBrowsingPrivately: () => false },
      "./contrast": { useReduceMotion: () => false, useReduceTransparency: () => false },
      "./design": { useDesign: () => "redesigned" },
      "./surfaceInk": { SurfaceInkProvider: Symbol("SurfaceInkProvider"), surfaceInkFor: () => ({}) },
      "../../lib/readableInk": { backdropIsDark: () => true, plateFace: () => ({ dark: true, fill: "#000" }), plateIsDark: () => true, readableVeil: (v: string) => v },
      "../../platform/systemGlass": { SystemGlass, systemGlassIsNative: () => native },
      "../../state/settings/store": { usePreferences: (selector: (p: typeof prefs) => unknown) => selector(prefs) },
      "../browsing/barGlassRules": { barUsesSystemGlass, INCOGNITO_GLASS_TINT },
      "./PlateGlyphs": { PlateSymbol: Symbol("PlateSymbol") },
      "./pressFeedback": {
        usePressStyle: (_kind: string, opts: Record<string, unknown>) => {
          pressStyleCalls.push(opts);
          return opts?.style ?? {};
        },
      },
      "./theme": { useIncognitoLook: () => false, useProfileLook: () => ({ isNeutral: true, tint: "#000", theme: [] }), useTheme: () => ({ dark: false, canvas: "#fff", backdrop: ["#fff"], start: { colors: ["#fff"], diagonal: false } }) },
      "./tokens": { capsule: (n: number) => n / 2, chromeInk: { light: { surface: "#fff", edge: "#ccc" }, dark: { surface: "#222", edge: "#444" } }, chromeLayout: { edge: 1 }, nativeClassicChrome: false, overlayInk: { glass: "rgba(0,0,0,0.4)", solidGlass: "#1c1c1e" }, shadowCss: () => "", smoothCorners: {}, space: { s: 8, l: 16 }, startInk: { veil: "rgba(0,0,0,0.1)" }, tabsInk: { incognitoBackdrop: ["#111"] }, voiceLayout: { cancel: 44, icon: 16 } },
    };
    const module = { exports: {} as Record<string, unknown> };
    const localRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
    new Function("require", "module", "exports", "React", code)(localRequire, module, module.exports, react);
    const OverlayCancelButton = module.exports.OverlayCancelButton as (p: Record<string, unknown>) => RenderedNode;
    const tree = expandTree(OverlayCancelButton({ label: "Cancel", onPress: () => undefined }));
    return { tree, SystemGlass, ChromeFrost, pressStyleCalls };
  };

  const standard = renderCancel({ interfaceStyle: "glass", glassClarity: 0.5 }, true);
  const overlayGlass = findNodes(standard.tree, (el) => el.type === standard.SystemGlass)[0]!;
  assert.equal(overlayGlass.props.clear, true);
  assert.equal(overlayGlass.props.incognito, true);
  assert.equal(overlayGlass.props.dark, true);
  assert.equal(overlayGlass.props.tint, INCOGNITO_GLASS_TINT);
  assert.equal(standard.pressStyleCalls[0]?.scales, false, "OverlayCancelButton never squishes on press");

  const customClarity = renderCancel({ interfaceStyle: "glass", glassClarity: 0.25 }, true);
  assert.equal(findNodes(customClarity.tree, (el) => el.type === customClarity.SystemGlass).length, 0, "custom clarity falls back off SystemGlass");
  assert.equal(findNodes(customClarity.tree, (el) => el.props?.testID === "overlayPlate").length, 1);

  const classic = renderCancel({ interfaceStyle: "classic", glassClarity: 0.5 }, true);
  assert.equal(findNodes(classic.tree, (el) => el.type === classic.SystemGlass).length, 0);

  const android = renderCancel({ interfaceStyle: "glass", glassClarity: 0.5 }, false);
  assert.equal(findNodes(android.tree, (el) => el.type === android.SystemGlass).length, 0);
});

test("high-frequency deck, start, Reader, mini player and Duo chrome controls disable scale squish", () => {
  const files = [
    "../search/StartBarButtons.tsx",
    "../tabs/ChromeButtons.tsx",
    "../tabs/DeckBottomBar.tsx",
    "../tabs/DeckHeader.tsx",
    "../tabs/TabGrid.tsx",
    "../duo/DuoToolbar.tsx",
    "../duo/DuoSidebar.tsx",
    "../browsing/ReaderView.tsx",
    "../media/MiniPlayer.tsx",
  ];
  for (const rel of files) {
    const text = readFileSync(resolve(BROWSING_DIR, rel), "utf8");
    assert.ok(text.includes("scales={false}") || text.includes("scales: false"), `${rel} disables press scale squish`);
  }
  const startPage = readFileSync(resolve(BROWSING_DIR, "../search/StartPage.tsx"), "utf8");
  const deckBottomBar = readFileSync(resolve(BROWSING_DIR, "../tabs/DeckBottomBar.tsx"), "utf8");
  const deckHeader = readFileSync(resolve(BROWSING_DIR, "../tabs/DeckHeader.tsx"), "utf8");
  assert.ok(startPage.includes("followsPage={false}"), "StartPage locks BarGlassGroup appearance to the start backdrop");
  assert.ok(deckBottomBar.includes("followsPage={false}"), "DeckBottomBar locks BarGlassGroup appearance to the deck backdrop");
  assert.ok(deckHeader.includes("followsPage={false}"), "DeckHeader locks BarGlassGroup appearance to the deck backdrop");
});

test("StartCircleButton fades NoticeDot with glyphFade in native glass mode while preserving dot position and fallback bar fade", () => {
  const startBarButtonsPath = resolve(BROWSING_DIR, "../search/StartBarButtons.tsx");
  const startPagePath = resolve(BROWSING_DIR, "../search/StartPage.tsx");
  const chromeButtonsPath = resolve(BROWSING_DIR, "../tabs/ChromeButtons.tsx");
  const buttonsCode = transpileCjs(startBarButtonsPath);
  const startPageCode = transpileCjs(startPagePath);
  const chromeButtonsCode = transpileCjs(chromeButtonsPath);
  const baseRequire = createRequire(startBarButtonsPath);
  const AnimatedView = Symbol("Animated.View");
  const NoticeDot = Symbol("NoticeDot");
  const PressInPlace = Symbol("PressInPlace");
  const BarGlass = Symbol("BarGlass");
  const BarGlassGroup = Symbol("BarGlassGroup");
  const PressedGlyph = Symbol("PressedGlyph");
  const PlateSystemGlyph = Symbol("PlateSystemGlyph");
  const View = Symbol("View");
  const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]): RenderedNode => ({
    type,
    props: { ...(props ?? {}), ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }) },
  });
  const react = { Fragment: Symbol("Fragment"), createElement, useEffect: () => undefined, useState: <T,>(v: T) => [v, () => undefined] as const };
  const dotBesideGlyph = (side: number) => ({ position: "absolute", top: side / 2 - 14, right: side / 2 - 14 });
  const loadChromeButtons = () => {
    const mod = { exports: {} as Record<string, unknown> };
    const mocks: Record<string, unknown> = {
      react,
      "react-native": { StyleSheet: { create: <T,>(s: T) => s }, View },
      "../../state/app/haptics": { haptics: { barPress: () => undefined } },
      "react-native-reanimated": { __esModule: true, default: { View: AnimatedView }, useAnimatedStyle: (fn: () => unknown) => fn() },
      "../../state/browse/store": { newIncognitoTab: () => undefined, newRegularTab: () => undefined, newTab: () => undefined, reopenLastClosed: () => undefined },
      "../../state/browse/tabMenus": { menuOpenedHaptic: () => undefined },
      "../../state/tabs/hooks": { useCanReopen: () => false, useIncognito: () => false },
      "../../lib/sharedWords": { actionWords: { newTab: "New Tab", newIncognitoTab: "New Incognito Tab" }, incognitoWords: { closeIncognitoTabs: "Close" } },
      "../ui": { BarPlusGlyph: Symbol("BarPlusGlyph"), capsule: (n: number) => n / 2, controlSize: { bar: 48 }, iconRoles: { newTab: "plus" }, PlateInk: Symbol("PlateInk"), PlateSymbol: Symbol("PlateSymbol"), PlateSystemGlyph, PressInPlace, startLayout: { circleGlyph: 16 } },
      "../ui/MenuTrigger": { MenuTrigger: Symbol("MenuTrigger") },
      "../ui/PressInPlace": { PressedGlyph },
      "../browsing/ChromeGlass": { ChromeGlass: Symbol("ChromeGlass") },
      "../browsing/PlusSurface": { PlusSurface: Symbol("PlusSurface") },
      "../browsing/BarGlass": { usePlusTint: () => ({ glass: null, glyph: null }) },
    };
    const req = (spec: string) => (spec in mocks ? mocks[spec] : baseRequire(spec));
    new Function("require", "module", "exports", "React", chromeButtonsCode)(req, mod, mod.exports, react);
    return mod.exports as { FadingGlyphs: (p: Record<string, unknown>) => RenderedNode };
  };
  const { FadingGlyphs } = loadChromeButtons();
  const buttonMod = { exports: {} as Record<string, unknown> };
  const buttonMocks: Record<string, unknown> = {
    react,
    "react-native": { StyleSheet: { create: <T,>(s: T) => s } },
    "../../state/app/haptics": { haptics: { barPress: () => undefined } },
    "../ui": { barGlyphLayout: { circle: { pointSize: 16, weight: "medium", side: 18 } }, capsule: (n: number) => n / 2, controlSize: { bar: 48 }, PlateSystemGlyph, PressInPlace },
    "../ui/PressInPlace": { PressedGlyph },
    "../ui/sfSymbolNames": { SF_SYMBOL_NAMES: { gearshape: "gearshape" } },
    "../browsing/BarGlass": { BarGlass },
    "../tabs/ChromeButtons": { FadingGlyphs },
    "../settings/UpdateDot": { NoticeDot, dotBesideGlyph, withUpdateWords: (l: string, d: boolean) => (d ? `${l}, update` : l) },
  };
  new Function("require", "module", "exports", "React", buttonsCode)((s: string) => (s in buttonMocks ? buttonMocks[s] : baseRequire(s)), buttonMod, buttonMod.exports, react);
  const StartCircleButton = buttonMod.exports.StartCircleButton as (p: Record<string, unknown>) => RenderedNode;

  const glyphFade = { value: 0 };
  const nativeTree = expandTree(StartCircleButton({ icon: "gearshape", label: "Settings", testID: "startBarSettings", dark: false, incognito: false, dot: true, glyphFade, onPress: () => undefined }));
  const dotWrapper = findNodes(nativeTree, (el) => el.props?.testID === "startBarSettingsDotFade")[0]!;
  assert.ok(dotWrapper, "NoticeDot is wrapped in FadingGlyphs");
  const wrapperStyles = Array.isArray(dotWrapper.props.style) ? dotWrapper.props.style : [dotWrapper.props.style];
  const opacityEntry = wrapperStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)) as { opacity: number } | undefined;
  assert.equal(opacityEntry?.opacity, 0, "NoticeDot fades to opacity 0 when glyphFade reaches 0");
  const dotNode = findNodes(dotWrapper, (el) => el.type === NoticeDot)[0]!;
  assert.deepEqual(dotNode.props.style, dotBesideGlyph(48), "NoticeDot keeps its exact dotBesideGlyph placement");

  glyphFade.value = 1;
  const visibleTree = expandTree(StartCircleButton({ icon: "gearshape", label: "Settings", testID: "startBarSettings", dark: false, incognito: false, dot: true, glyphFade, onPress: () => undefined }));
  const visibleDotWrapper = findNodes(visibleTree, (el) => el.props?.testID === "startBarSettingsDotFade")[0]!;
  const visibleStyles = Array.isArray(visibleDotWrapper.props.style) ? visibleDotWrapper.props.style : [visibleDotWrapper.props.style];
  const visibleOpacity = visibleStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)) as { opacity: number } | undefined;
  assert.equal(visibleOpacity?.opacity, 1);

  const fallbackTree = expandTree(StartCircleButton({ icon: "gearshape", label: "Settings", testID: "startBarSettings", dark: false, incognito: false, dot: true, onPress: () => undefined }));
  const fallbackWrapper = findNodes(fallbackTree, (el) => el.props?.testID === "startBarSettingsDotFade")[0]!;
  const fallbackStyles = Array.isArray(fallbackWrapper.props.style) ? fallbackWrapper.props.style : [fallbackWrapper.props.style];
  assert.equal(fallbackStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)), undefined, "fallback mode leaves opacity to StartPage whole-bar fade");

  const renderStartPage = (systemGlass: boolean, trayUp: boolean) => {
    const mod = { exports: {} as Record<string, unknown> };
    const startPageMocks: Record<string, unknown> = {
      react,
      "react-native": { StyleSheet: { absoluteFill: {}, create: <T,>(s: T) => s }, useWindowDimensions: () => ({ width: 402, height: 874 }), View },
      "react-native-reanimated": { __esModule: true, default: { View: AnimatedView }, useAnimatedStyle: (fn: () => unknown) => fn(), useSharedValue: <T,>(v: T) => ({ value: v }), withTiming: (v: unknown) => v },
      "react-native-safe-area-context": { useSafeAreaInsets: () => ({ top: 59, right: 0, bottom: 34, left: 0 }) },
      "../../state/app/rootSize": { measuredOr: (_m: unknown, w: unknown) => w, useRootSize: () => null },
      "../../state/browse/store": { openArchive: () => undefined, openSpaces: () => undefined, showDeck: () => undefined },
      "../../state/search/hooks": { useSearchOpen: () => trayUp },
      "../../state/settings/hooks": { openSettings: () => undefined },
      "../../state/sync/hooks": { useSyncEnabled: () => false },
      "../../state/telemetry/telemetry": { countUsage: () => undefined },
      "../../state/tabs/hooks": { useHasTabs: () => true, useIncognito: () => false },
      "../../lib/sharedWords": { actionWords: { newTab: "New Tab", newIncognitoTab: "New Incognito Tab" }, destinationWords: { settings: "Settings", spaces: "Spaces", archive: "Archive" } },
      "../ui": { chromeLayout: { barSideInset: 24 }, controlSize: { bar: 48 }, floatingBarLayout: { gap: 12 }, FrostSource: Symbol("FrostSource"), GlassSource: Symbol("GlassSource"), iPhoneOr: <T,>(a: T) => a, space: { s: 8, l: 16 }, START_FROST: "start", startLayout: { barGap: 12, barPlus: { width: 120 } }, startMotion: { reduced: 100, rise: 200, trayScale: 0.96 }, tabsCurve: { easeOut: () => 0, depart: () => 0 }, tabsLayout: { menuWidth: 220 }, useBackdropDark: () => false, useReduceMotion: () => false },
      "../browsing/BarGlass": { BarGlassGroup, useBarSystemGlass: () => systemGlass },
      "./StartBarButtons": { StartCircleButton },
      "../../state/appUpdate/store": { useUpdateDot: () => true },
      "../tabs/ChromeButtons": { PlusMenuButton: Symbol("PlusMenuButton") },
      "./StartSpaces": { StartMark: Symbol("StartMark"), StartSpaces: Symbol("StartSpaces"), startBarCenterY: () => 780 },
      "../ui/useBottomBarLayout": { useBottomBarLayout: () => ({ span: { left: 24, right: 24 }, strip: null }) },
      "../../state/tabs/store": { prepareArchive: () => undefined },
      "../../lib/bottomBarSpan": { barSpanCenter: () => 201, besideStrip: () => ({}), DUO_BAR: { button: 48 } },
    };
    const startReq = createRequire(startPagePath);
    new Function("require", "module", "exports", "React", startPageCode)((s: string) => (s in startPageMocks ? startPageMocks[s] : startReq(s)), mod, mod.exports, react);
    return expandTree((mod.exports.StartPage as () => RenderedNode)());
  };

  const nativeStartOpen = renderStartPage(true, true);
  const nativeStartBar = findNodes(nativeStartOpen, (el) => el.props?.testID === "startBar")[0]!;
  const nativeBarStyles = Array.isArray(nativeStartBar.props.style) ? nativeStartBar.props.style : [nativeStartBar.props.style];
  assert.equal(nativeBarStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)), undefined, "native glass StartPage omits whole-bar opacity");
  const nativeDotFade = findNodes(nativeStartOpen, (el) => el.props?.testID === "startBarSettingsDotFade")[0]!;
  const nativeDotStyles = Array.isArray(nativeDotFade.props.style) ? nativeDotFade.props.style : [nativeDotFade.props.style];
  assert.equal((nativeDotStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)) as { opacity: number } | undefined)?.opacity, 0, "native glass StartPage fades NoticeDot to 0 when tray opens");

  const fallbackStartOpen = renderStartPage(false, true);
  const fallbackStartBar = findNodes(fallbackStartOpen, (el) => el.props?.testID === "startBar")[0]!;
  const fallbackBarStyles = Array.isArray(fallbackStartBar.props.style) ? fallbackStartBar.props.style : [fallbackStartBar.props.style];
  assert.equal((fallbackBarStyles.find((s) => s && typeof s === "object" && "opacity" in (s as Record<string, unknown>)) as { opacity: number } | undefined)?.opacity, 0, "fallback StartPage keeps whole-bar opacity fade");
});
