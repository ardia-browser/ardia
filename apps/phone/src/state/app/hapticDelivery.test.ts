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

test("the dial fires on notch entry before queued React Native updates run", () => {
  type Point = { x: number; y: number };
  const callbacks = new Map<string, (event: Point, success?: boolean) => void>();
  const queue: (() => void)[] = [];
  const strikes: string[] = [];
  const changes: [number, boolean][] = [];
  const gesture = {
    withTestId: () => gesture,
    minDistance: () => gesture,
    onBegin: (fn: (p: Point) => void) => { callbacks.set("begin", fn); return gesture; },
    onUpdate: (fn: (p: Point) => void) => { callbacks.set("update", fn); return gesture; },
    onEnd: (fn: (p: Point, ok?: boolean) => void) => { callbacks.set("end", fn); return gesture; },
    onFinalize: () => gesture,
  };
  const { DirectionDial } = load<typeof import("../../components/settings/ThemeControls")>("../../components/settings/ThemeControls.tsx", {
    react: { useMemo: (make: () => unknown) => make(), useRef: (current: unknown) => ({ current }) },
    "react-native": { StyleSheet: { create: (styles: unknown) => styles } },
    "react-native-gesture-handler": { Gesture: { Pan: () => gesture } },
    "react-native-reanimated": {
      useSharedValue: (value: unknown) => ({ value }),
      runOnJS: (fn: (...args: unknown[]) => void) => (...args: unknown[]) => queue.push(() => fn(...args)),
    },
    "../../state/app/haptics": { haptic: (event: string) => strikes.push(event) },
    "react-native-svg": {},
    "@ardia/core/src/theme.ts": {},
    "../../lib/themeEditor": { ...themeEditor, padWedges: () => [], padCentre: () => "" },
    "../ui": {
      capsule: () => 0, font: {}, ink: {}, press: {}, settingsLayout: {}, space: {}, themeEditorInk: {},
      themeEditorLayout: { dial: 100, dialSnap: 4, dialNotch: 45 }, useTheme: () => ({}),
    },
    "./SettingsKit": {},
  }, { createElement: () => null });

  DirectionDial({ angle: 0, onChange: (...args) => changes.push(args), onCancel: () => {} });
  callbacks.get("begin")!({ x: 50, y: 0 });
  callbacks.get("update")!({ x: 50, y: 5 });
  callbacks.get("update")!({ x: 65, y: 0 });
  callbacks.get("update")!({ x: 100, y: 50 });
  callbacks.get("end")!({ x: 100, y: 50 }, true);

  assert.deepEqual(strikes, ["detent", "detent"]);
  assert.deepEqual(changes, []);
  for (const report of queue) report();
  assert.deepEqual(changes, [[0, false], [0, false], [17, false], [90, false], [90, true]]);
});

test("a camera callback captured before Cancel cannot play a scan haptic or submit a phrase", () => {
  const elements = new Map<string, { onCode?: (text: string) => void; onPress?: () => void }>();
  const pending: (() => void)[] = [];
  const events: string[] = [];
  const { SyncScan } = load<typeof import("../../components/sync/SyncScan")>("../../components/sync/SyncScan.tsx", {
    react: {
      useEffect: () => {},
      useLayoutEffect: (effect: () => unknown) => effect(),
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
    setTimeout: (callback: () => void) => pending.push(callback),
  });

  SyncScan({ onScan: () => events.push("scan"), onEnterWords: () => {}, onCancel: () => events.push("cancel") });
  const read = elements.get("camera")!.onCode!;
  elements.get("cancel")!.onPress!();
  read("phrase");
  read("invalid");
  for (const callback of pending) callback();
  assert.deepEqual(events, ["cancel"]);
});
