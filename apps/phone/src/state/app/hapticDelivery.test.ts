import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import ts from "typescript";
import * as themeEditor from "../../lib/themeEditor.ts";
import { scanJudge } from "../sync/syncRules.ts";
import * as hapticRules from "./hapticRules.ts";

function load<T>(path: string, dependencies: Record<string, unknown>, globals: Record<string, unknown> = {}): T {
  const file = new URL(path, import.meta.url);
  const exports = {};
  const require = (name: string) => {
    assert.ok(name in dependencies, name);
    return dependencies[name];
  };
  const source = ts.transpileModule(readFileSync(file, "utf8"), {
    fileName: file.pathname,
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.React, jsxFactory: "createElement", jsxFragmentFactory: "Fragment" },
  });
  runInNewContext(source.outputText, { ...globals, exports, require }, { filename: file.pathname });
  return exports as T;
}

test("a missing shared-object voice falls back for one event and retries on the next", () => {
  let now = 1000;
  let lookups = 0;
  const fired: string[] = [];
  const voice = {
    __expo_shared_object_id__: 42,
    fire: (_event: string, _time: number, via: string) => fired.push(via),
  };
  const { haptic } = load<typeof import("./haptics")>("./haptics.ts", {
    "@ardia/phone-native": { nativeHaptics: { voice: () => voice } },
    expo: { installOnUIRuntime: () => {} },
    "react-native-worklets": {
      getUIRuntimeHolder: () => ({}),
      scheduleOnRN: (callback: (...args: string[]) => void, ...args: string[]) => callback(...args),
    },
    "./hapticRules": hapticRules,
  }, {
    Date: { now: () => now },
    expo: { SharedObject: { __resolveInWorklet: (id: number) => {
      assert.equal(id, 42);
      return ++lookups === 1 ? undefined : voice;
    } } },
  });

  haptic("detent");
  now += 35;
  haptic("detent");
  now += 35;
  haptic("detent");

  assert.deepEqual(fired, ["hop no voice", "ui", "ui"]);
  assert.equal(lookups, 2);
});

function mountDial() {
  type Point = { x: number; y: number };
  const callbacks = new Map<string, (event: Point, success?: boolean) => void>();
  const queue: (() => void)[] = [];
  const strikes: [string, string][] = [];
  const changes: [number, boolean][] = [];
  const commits: { angle: number; fromDrag: boolean }[] = [];
  const sharedValues: { value: unknown }[] = [];
  const refs: { current: unknown }[] = [];
  let sharedIndex = 0;
  let refIndex = 0;
  let rotation: () => { transform: [{ rotate: string }] };
  let cancellations = 0;
  const handStyle = {};
  const angleOnUI = () => rotation().transform[0].rotate;
  const gesture = {
    withTestId: () => gesture,
    minDistance: () => gesture,
    onBegin: (fn: (p: Point) => void) => { callbacks.set("begin", fn); return gesture; },
    onUpdate: (fn: (p: Point) => void) => { callbacks.set("update", fn); return gesture; },
    onEnd: (fn: (p: Point, ok?: boolean) => void) => { callbacks.set("end", fn); return gesture; },
    onFinalize: (fn: (p: Point, ok?: boolean) => void) => { callbacks.set("finalize", fn); return gesture; },
  };
  const { DirectionDial } = load<typeof import("../../components/settings/ThemeControls")>("../../components/settings/ThemeControls.tsx", {
    react: { useLayoutEffect: (effect: () => void) => effect(), useMemo: (make: () => unknown) => make(), useRef: (current: unknown) => refs[refIndex++] ??= { current } },
    "react-native": { StyleSheet: { create: (styles: unknown) => styles } },
    "react-native-gesture-handler": { Gesture: { Pan: () => gesture } },
    "react-native-reanimated": {
      default: { View: "animated" },
      useSharedValue: (value: unknown) => sharedValues[sharedIndex++] ??= { value },
      useAnimatedStyle: (style: typeof rotation) => { rotation = style; return handStyle; },
      runOnJS: (fn: (...args: unknown[]) => void) => (...args: unknown[]) => queue.push(() => fn(...args)),
      runOnUI: (fn: (angle: number) => void) => fn,
    },
    "../../state/app/haptics": { haptic: (event: string) => strikes.push([event, angleOnUI()]) },
    "react-native-svg": {},
    "@ardia/core/src/theme.ts": {},
    "../../lib/themeEditor": { ...themeEditor, padWedges: () => [], padCentre: () => "" },
    "../ui": {
      capsule: () => 0, font: {}, ink: {}, press: {}, settingsLayout: {}, space: {}, themeEditorInk: {},
      themeEditorLayout: { dial: 100, dialSnap: 4, dialNotch: 45 }, useTheme: () => ({}),
    },
    "./SettingsKit": {},
  }, {
    createElement: (type: string, props: { style?: unknown[] }) => {
      if (type === "animated") assert.equal(props.style?.[1], handStyle);
      return null;
    },
  });

  const render = (angle: number, committed = { angle, fromDrag: false }) => {
    sharedIndex = 0;
    refIndex = 0;
    const props = {
      angle,
      committed,
      onChange: (next: number, settle: boolean, fromDrag = false) => {
        changes.push([next, settle]);
        if (settle) commits.push({ angle: next, fromDrag });
      },
      onCancel: () => cancellations++,
    };
    DirectionDial(props);
  };
  const flushReports = () => queue.splice(0).forEach((report) => report());
  return { render, callbacks, angleOnUI, flushReports, changes, commits, strikes, cancellations: () => cancellations };
}

test("the dial rotates with each detent and restores its angle and notch tracking on cancel", () => {
  const { render, callbacks, angleOnUI, flushReports, changes, strikes, cancellations } = mountDial();
  const right = { x: 100, y: 50 };
  render(0);
  callbacks.get("begin")!({ x: 50, y: 0 });
  callbacks.get("update")!({ x: 50, y: 5 });
  callbacks.get("update")!({ x: 65, y: 0 });
  assert.equal(angleOnUI(), "17deg");
  callbacks.get("update")!(right);
  render(17, { angle: 0, fromDrag: false });
  assert.equal(angleOnUI(), "90deg");
  callbacks.get("finalize")!(right, false);
  assert.equal(angleOnUI(), "0deg");
  callbacks.get("begin")!(right);
  callbacks.get("end")!(right, true);
  callbacks.get("finalize")!(right, true);
  assert.equal(angleOnUI(), "90deg");

  assert.deepEqual(strikes, [["detent", "0deg"], ["detent", "90deg"], ["detent", "90deg"]]);
  assert.deepEqual(changes, []);
  flushReports();
  assert.deepEqual(changes, [[0, false], [0, false], [17, false], [90, false], [90, false], [90, true]]);
  assert.equal(cancellations(), 1);
  render(135);
  assert.equal(angleOnUI(), "135deg");
});

test("delayed dial commits preserve the latest settled angle and external angles still apply", () => {
  const { render, callbacks, angleOnUI, flushReports, commits, cancellations } = mountDial();
  render(0);
  for (const point of [{ x: 100, y: 50 }, { x: 50, y: 100 }]) {
    callbacks.get("begin")!(point);
    callbacks.get("end")!(point, true);
    callbacks.get("finalize")!(point, true);
    flushReports();
  }
  assert.equal(angleOnUI(), "180deg");

  render(90, commits[0]!);
  assert.equal(angleOnUI(), "180deg");
  const left = { x: 0, y: 50 };
  callbacks.get("begin")!(left);
  assert.equal(angleOnUI(), "270deg");
  callbacks.get("finalize")!(left, false);
  assert.equal(angleOnUI(), "180deg");
  flushReports();
  assert.equal(cancellations(), 1);

  render(270);
  assert.equal(angleOnUI(), "270deg");
  render(180, commits[1]!);
  assert.equal(angleOnUI(), "270deg");
});

test("a sibling intensity edit preserves the pending dial commit and cancel angle", () => {
  const { render, callbacks, angleOnUI, flushReports, commits } = mountDial();
  const bottom = { x: 50, y: 100 };
  const left = { x: 0, y: 50 };
  render(90);
  callbacks.get("begin")!(bottom);
  callbacks.get("end")!(bottom, true);
  callbacks.get("finalize")!(bottom, true);
  assert.equal(angleOnUI(), "180deg");
  assert.deepEqual(commits, []);

  render(90, { angle: 90, fromDrag: false });
  assert.equal(angleOnUI(), "180deg");
  flushReports();
  assert.deepEqual(commits, [{ angle: 180, fromDrag: true }]);
  render(180, commits[0]!);
  assert.equal(angleOnUI(), "180deg");

  callbacks.get("begin")!(left);
  assert.equal(angleOnUI(), "270deg");
  callbacks.get("finalize")!(left, false);
  assert.equal(angleOnUI(), "180deg");
  render(270);
  assert.equal(angleOnUI(), "270deg");
});

function mountScan() {
  const elements = new Map<string, { onCode?: (text: string) => void; onPress?: () => void }>();
  const pending = new Set<() => void>();
  const events: string[] = [];
  let unmount: (() => void) | undefined;
  const { SyncScan } = load<typeof import("../../components/sync/SyncScan")>("../../components/sync/SyncScan.tsx", {
    react: {
      useEffect: () => {},
      useLayoutEffect: (effect: () => () => void) => { unmount = effect(); },
      useRef: (current: unknown) => ({ current }),
      useState: (value: unknown) => [value === "checking" ? "granted" : value, () => {}],
    },
    "react-native": { StyleSheet: { create: (styles: unknown) => styles } },
    "react-native-safe-area-context": { useSafeAreaInsets: () => ({ top: 0, bottom: 0 }) },
    "../../state/sync/scan": { makeScanJudge: () => scanJudge((text) => text === "phrase") },
    "../../state/app/haptics": { haptic: (event: string) => events.push(event) },
    "../../state/sync/syncRules": {},
    "../../lib/platformCopy": {},
    "../../lib/sharedWords": { syncWords: {}, dismissWords: {} },
    "react-native-reanimated": {},
    "react-native-svg": {},
    "../ui": { CodeCamera: "camera", controlSize: {}, font: {}, ink: {}, scanInk: {}, scanLayout: {}, scanMotion: {}, space: {} },
    "../ui/LookViews": { OverlayCancelButton: "cancel" },
  }, {
    Fragment: "fragment",
    createElement: (type: string, props: { onCode?: (text: string) => void; onPress?: () => void }) => elements.set(type, props),
    setTimeout: (callback: () => void) => { pending.add(callback); return callback; },
    clearTimeout: (callback: () => void) => pending.delete(callback),
  });

  SyncScan({ onScan: () => events.push("scan"), onEnterWords: () => {}, onCancel: () => events.push("cancel") });
  return { read: elements.get("camera")!.onCode!, cancel: elements.get("cancel")!.onPress!, unmount: unmount!, pending, events };
}

test("a camera callback captured before Cancel cannot play a scan haptic or submit a phrase", () => {
  const { read, cancel, pending, events } = mountScan();
  cancel();
  read("phrase");
  read("invalid");
  for (const callback of pending) callback();
  assert.deepEqual(events, ["cancel"]);
});

test("Cancel or unmount clears a scan accepted during the camera shutdown delay", () => {
  for (const close of ["cancel", "unmount"] as const) {
    const scanner = mountScan();
    scanner.read("phrase");
    const [scan] = scanner.pending;
    assert.ok(scan);
    scanner[close]();
    assert.equal(scanner.pending.has(scan), false);
    scan();
    for (const callback of scanner.pending) callback();
    assert.deepEqual(scanner.events, close === "cancel" ? ["detent", "cancel"] : ["detent"]);
  }
});
