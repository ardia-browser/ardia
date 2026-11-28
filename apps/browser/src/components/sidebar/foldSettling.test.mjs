import assert from "node:assert/strict";
import { test } from "node:test";
import { createRequire } from "node:module";
const nodeRequire = createRequire(import.meta.url);
globalThis.require ??= (id) => (id.endsWith("useAnimatedProps") ? { default: (props) => [props, () => {}] } : nodeRequire(id));
await import("../../test-native/index.ts");
const frames = new Map();
let nextFrame = 1;
globalThis.requestAnimationFrame = (run) => {
  const id = nextFrame++;
  frames.set(id, run);
  return id;
};
globalThis.cancelAnimationFrame = (id) => void frames.delete(id);
const drainFrames = () => {
  const due = [...frames.values()];
  frames.clear();
  for (const run of due) run(0);
  return due.length;
};
const { mount } = await import("../../test-hooks.mjs");
const { Animated } = await import("react-native");
const { Fold, FoldSettling } = await import("./Fold.tsx");

const ROW = 30;
const entries = (n) => Array.from({ length: n }, (_, i) => ({ key: `tab:t${i}`, node: null }));
const rowsIn = (element) => {
  const inner = element.props.children;
  const provider = [inner.props.children].flat().find((c) => c?.type === FoldSettling.Provider);
  return provider.props.children.filter((slot) => slot?.key?.startsWith("tab:")).length;
};
const fold = (settling, n = 500) =>
  mount(() => Fold({ fold: { open: new Animated.Value(1), moving: false, finish() {} }, collapsed: false, entries: entries(n), rowHeight: () => ROW }), { contexts: [[FoldSettling, settling]] });

test("an open fold mounted while an ancestor is still moving or filling in mounts one window of rows, not its whole list", () => {
  const settling = fold(true);
  const shown = rowsIn(settling.value);
  assert.ok(shown > 0 && shown < 100, `mounted ${shown} of 500`);
  settling.unmount();
});

test("an open fold mounted with nothing above it settling mounts every row, as before", () => {
  const settled = fold(false);
  assert.equal(rowsIn(settled.value), 500);
  settled.unmount();
});

const settlingFlag = (element) => [element.props.children.props.children].flat().find((c) => c?.type === FoldSettling.Provider).props.value;

test("a fold still filling in after its ancestors settle tells the folds inside it to wait, so a group it reaches mounts in slices too", () => {
  const filling = fold(true);
  const element = filling.setContext(FoldSettling, false);
  assert.ok(rowsIn(element) < 500, "it is still filling in");
  assert.equal(settlingFlag(element), true);
  filling.unmount();
});

test("a fold with every row mounted lets the folds inside it fill in", () => {
  const settled = fold(false);
  assert.equal(settlingFlag(settled.value), false);
  settled.unmount();
});

test("once its ancestors settle, a deferred fold fills in every row and then lets the folds inside it fill too", () => {
  const filling = fold(true);
  let element = filling.setContext(FoldSettling, false);
  for (let i = 0; i < 400 && drainFrames(); i++) element = filling.value;
  assert.equal(rowsIn(element), 500);
  assert.equal(settlingFlag(element), false);
  assert.equal(frames.size, 0, "nothing left scheduled");
  filling.unmount();
});

test("a fold still filling in mounts every row at once when a drag or a reveal asks", async () => {
  const { flushFolds, foldsFilling } = await import("./foldFlush.ts");
  const filling = fold(true);
  const element = filling.setContext(FoldSettling, false);
  assert.ok(rowsIn(element) < 500);
  assert.equal(foldsFilling(""), true);
  void flushFolds("");
  assert.equal(rowsIn(filling.value), 500);
  assert.equal(foldsFilling(""), false);
  filling.unmount();
});

test("opening a fold with a kept row lays the rows past the window out at full height, so a reveal sees the settled length", () => {
  const kept = mount(() => Fold({ fold: { open: new Animated.Value(0), moving: true, finish() {} }, collapsed: false, entries: entries(200), keep: "tab:t150", rowHeight: () => ROW }), { contexts: [[FoldSettling, false]] });
  const slots = [kept.value.props.children.props.children].flat().find((c) => c?.type === FoldSettling.Provider).props.children;
  const far = slots.filter((slot) => slot?.key?.startsWith("tab:t1") && Number(slot.key.slice(5)) > 100);
  assert.ok(far.length > 0);
  for (const slot of far) assert.notDeepEqual(slot.props.children.props.style, { display: "none" });
  kept.unmount();
});

test("a fold still moving finishes its motion when a drag or a reveal flushes it", async () => {
  const { flushFolds, foldsFilling } = await import("./foldFlush.ts");
  let finished = 0;
  const moving = mount(() => Fold({ fold: { open: new Animated.Value(0.4), moving: true, finish: () => finished++ }, collapsed: false, entries: entries(10), rowHeight: () => ROW }), { contexts: [[FoldSettling, false]] });
  assert.equal(foldsFilling(""), true, "a moving fold counts as pending");
  void flushFolds("");
  assert.equal(finished, 1);
  moving.unmount();
});

test("useShownRowRef keeps the visible row registered across a folded-away duplicate with the same id", async () => {
  const { FoldedAway, useShownRowRef } = await import("./hoverController.ts");
  const { rowView } = await import("../../state/sidebar/sidebarUi.ts");
  const source = (initial) => {
    let value = initial;
    const listeners = new Set();
    return {
      away: () => value,
      set(next) {
        value = next;
        for (const fn of [...listeners]) fn();
      },
      subscribe(fn) {
        listeners.add(fn);
        return () => void listeners.delete(fn);
      },
    };
  };
  const nestedAway = source(false);
  const flatAway = source(false);
  const nestedView = { name: "nested" };
  const flatView = { name: "flat" };
  const nested = mount(() => useShownRowRef("w-row-ref", "t4"), { contexts: [[FoldedAway, nestedAway]] });
  nested.value(nestedView);
  assert.equal(rowView("w-row-ref", "t4"), nestedView);
  nestedAway.set(true);
  assert.equal(rowView("w-row-ref", "t4"), undefined);
  const flat = mount(() => useShownRowRef("w-row-ref", "t4"), { contexts: [[FoldedAway, flatAway]] });
  flat.value(flatView);
  assert.equal(rowView("w-row-ref", "t4"), flatView);
  nestedAway.set(false);
  assert.equal(rowView("w-row-ref", "t4"), nestedView);
  flat.value(null);
  flat.unmount();
  assert.equal(rowView("w-row-ref", "t4"), nestedView, "unmounting the flat copy does not clear the nested row");
  nested.value(null);
  nested.unmount();
  assert.equal(rowView("w-row-ref", "t4"), undefined);
});

test("Fold with flattened nested kept entries mounts only the kept tab while collapsed and swaps cleanly on expand and re-collapse", async () => {
  const { useBrowser } = await import("../../state/browser/store.ts");
  const { groupEntries, groupFoldEntries, keptEntries } = await import("../../state/sidebar/entries.ts");
  const S = () => useBrowser.getState();
  const profile = { id: "default", name: "Personal", color: "plum", icon: null, createdAt: 0 };
  const makeTab = (i) => ({
    id: `t${i}`, windowId: "w", profileId: "default", url: `https://example.com/${i}`, title: `Tab ${i}`, favicon: null, pinned: false,
    muted: false, zoom: 1, customTitle: null, customIcon: null, pinnedUrl: null, page: { kind: "idle" }, openerId: null, createdAt: i, lastActiveAt: i,
  });
  const tabs = Array.from({ length: 6 }, (_, i) => makeTab(i));
  S().hydrate({
    profiles: { default: profile },
    windows: { w: { id: "w", profileId: "default", kind: "main", tabIds: tabs.map((t) => t.id), activeTabIds: { default: "t4" }, sidebarOpen: true, frame: [0, 0, 1200, 800], createdAt: 0 } },
    tabs: Object.fromEntries(tabs.map((t) => [t.id, t])),
    groups: {
      g: { id: "g", windowId: "w", profileId: "default", name: "Top", icon: null, color: null, collapsed: true, pinned: false, tabIds: ["t1", "t2", "t3", "t4", "t5"], createdAt: 0 },
      n: { id: "n", windowId: "w", profileId: "default", name: "Nested", icon: null, color: null, collapsed: true, pinned: false, tabIds: ["t3", "t4"], parentId: "g", createdAt: 0 },
    },
  });
  const slotsOf = (element) => {
    const inner = element.props.children;
    const provider = [inner.props.children].flat().find((c) => c?.type === FoldSettling.Provider);
    return provider.props.children;
  };
  let collapsed = true;
  const open = new Animated.Value(0);
  const view = mount(
    () => {
      const s = S();
      const direct = groupEntries(s, "g");
      const kept = keptEntries(s, "w", "default", "g");
      const list = groupFoldEntries(s, direct, collapsed ? kept : []);
      return Fold({
        fold: { open, moving: false, finish() {} },
        collapsed,
        entries: list.map((key) => ({ key, node: null })),
        keep: kept,
        rowHeight: () => ROW,
      });
    },
    { contexts: [[FoldSettling, false]] },
  );
  let slots = slotsOf(view.value);
  assert.deepEqual(slots.map((s) => s.key), ["t:t4"], "collapsed: only the flattened nested tab mounts, never g:n");
  assert.equal(slots[0].props.value.away(), false);
  assert.equal(slots[0].props.children.props.style, null);

  collapsed = false;
  open.setValue(1);
  view.rerender();
  slots = slotsOf(view.value);
  assert.deepEqual(slots.map((s) => s.key), ["t:t1", "t:t2", "g:n", "t:t5"], "expanded: direct entries mount and the flat duplicate is gone");
  assert.equal(slots.find((s) => s.key === "g:n").props.value.away(), false);

  collapsed = true;
  open.setValue(0);
  view.rerender();
  slots = slotsOf(view.value);
  assert.equal(slots.find((s) => s.key === "t:t4").props.value.away(), false);
  assert.equal(slots.find((s) => s.key === "t:t4").props.children.props.style, null);
  assert.equal(slots.find((s) => s.key === "g:n").props.value.away(), true);
  assert.equal(slots.find((s) => s.key === "g:n").props.children.props.style.height, 0);
  view.unmount();
});

test("Fold preserves the visible flattened nested row on the first frame of both expand and collapse transitions", async () => {
  const { useBrowser } = await import("../../state/browser/store.ts");
  const { groupEntries, groupFoldEntries, keptEntries } = await import("../../state/sidebar/entries.ts");
  const S = () => useBrowser.getState();
  const profile = { id: "default", name: "Personal", color: "plum", icon: null, createdAt: 0 };
  const makeTab = (i) => ({
    id: `t${i}`, windowId: "w", profileId: "default", url: `https://example.com/${i}`, title: `Tab ${i}`, favicon: null, pinned: false,
    muted: false, zoom: 1, customTitle: null, customIcon: null, pinnedUrl: null, page: { kind: "idle" }, openerId: null, createdAt: i, lastActiveAt: i,
  });
  const tabs = Array.from({ length: 6 }, (_, i) => makeTab(i));
  S().hydrate({
    profiles: { default: profile },
    windows: { w: { id: "w", profileId: "default", kind: "main", tabIds: tabs.map((t) => t.id), activeTabIds: { default: "t4" }, sidebarOpen: true, frame: [0, 0, 1200, 800], createdAt: 0 } },
    tabs: Object.fromEntries(tabs.map((t) => [t.id, t])),
    groups: {
      g: { id: "g", windowId: "w", profileId: "default", name: "Top", icon: null, color: null, collapsed: true, pinned: false, tabIds: ["t1", "t2", "t3", "t4", "t5"], createdAt: 0 },
      n: { id: "n", windowId: "w", profileId: "default", name: "Nested", icon: null, color: null, collapsed: true, pinned: false, tabIds: ["t3", "t4"], parentId: "g", createdAt: 0 },
    },
  });
  const slotsOf = (element) => {
    const inner = element.props.children;
    const provider = [inner.props.children].flat().find((c) => c?.type === FoldSettling.Provider);
    return provider.props.children;
  };
  let collapsed = true;
  let moving = false;
  let handoff = [];
  const open = new Animated.Value(0);
  const view = mount(
    () => {
      const s = S();
      const direct = groupEntries(s, "g");
      const kept = keptEntries(s, "w", "default", "g");
      const list = groupFoldEntries(s, direct, collapsed ? kept : handoff);
      return Fold({
        fold: { open, moving, finish() {} },
        collapsed,
        entries: list.map((key) => ({ key, node: null })),
        keep: kept,
        handoff,
        rowHeight: () => ROW,
      });
    },
    { contexts: [[FoldSettling, false]] },
  );

  collapsed = false;
  moving = true;
  handoff = ["t:t4"];
  open.setValue(0);
  view.rerender();
  assert.equal(view.value.props.style, null, "expanding with handoff keeps outer unclipped");
  let slots = slotsOf(view.value);
  const flatSlot = slots.find((s) => s.key === "t:t4");
  assert.ok(flatSlot, "flattened row stays mounted during expand handoff");
  assert.equal(flatSlot.props.value.away(), true);
  const flatStyle = flatSlot.props.children.props.style;
  assert.equal(flatStyle.height, 0.5, "first expand frame glides the handoff row shut");
  assert.deepEqual(flatStyle.opacity.config, { inputRange: [0, 1], outputRange: [1, 0] }, "first expand frame fades the handoff row from 1 to 0");
  const openingNested = slots.find((s) => s.key === "g:n");
  assert.equal(openingNested.props.children.props.style.opacity, open, "nested group opens in parallel");

  moving = false;
  handoff = [];
  view.rerender();
  assert.equal(slotsOf(view.value).some((s) => s.key === "t:t4"), false, "handoff row unmounts once settled");

  collapsed = true;
  moving = true;
  handoff = ["t:t4"];
  open.setValue(1);
  view.rerender();
  assert.equal(view.value.props.style, null, "collapsing keeps outer unclipped");
  slots = slotsOf(view.value);
  const keptSlot = slots.find((s) => s.key === "t:t4");
  assert.ok(keptSlot, "first collapse frame mounts the incoming flattened row");
  assert.deepEqual(keptSlot.props.children.props.style.opacity.config, { inputRange: [0, 1], outputRange: [1, 0] });
  const nestedSlot = slots.find((s) => s.key === "g:n");
  assert.equal(nestedSlot.props.value.away(), true);
  assert.equal(nestedSlot.props.children.props.style.height, 0.5);
  assert.equal(nestedSlot.props.children.props.style.opacity, open);
  view.unmount();
});

test("expanding past a tall child keeps the outgoing flattened row in collapsed reach instead of hiding it", () => {
  let collapsed = true;
  let moving = false;
  let handoff = [];
  const open = new Animated.Value(0);
  const view = mount(
    () =>
      Fold({
        fold: { open, moving, finish() {} },
        collapsed,
        entries: [
          { key: "g:n", node: null },
          { key: "t:t4", node: null },
        ],
        keep: ["t:t4"],
        handoff,
        rowHeight: (key) => (key === "g:n" ? 1800 : ROW),
      }),
    { contexts: [[FoldSettling, false]] },
  );
  collapsed = false;
  moving = true;
  handoff = ["t:t4"];
  view.rerender();
  const slots = [view.value.props.children.props.children].flat().find((c) => c?.type === FoldSettling.Provider).props.children;
  const flatStyle = slots.find((s) => s.key === "t:t4").props.children.props.style;
  assert.notDeepEqual(flatStyle, { display: "none" }, "outgoing row at collapsed y=0 stays animated");
  assert.deepEqual(flatStyle.opacity.config, { inputRange: [0, 1], outputRange: [1, 0] });
  view.unmount();
});

test("useShownWhile re-renders a rename target when its fold finishes opening and becomes visible", async () => {
  const { FoldedAway, useShownWhile } = await import("./hoverController.ts");
  let away = true;
  const listeners = new Set();
  const source = {
    away: () => away,
    set(next) {
      away = next;
      for (const fn of [...listeners]) fn();
    },
    subscribe(fn) {
      listeners.add(fn);
      return () => void listeners.delete(fn);
    },
  };
  let target = true;
  const hook = mount(() => useShownWhile(target), { contexts: [[FoldedAway, source]] });
  assert.equal(hook.value, false, "suppressed while fold is still moving/away");
  source.set(false);
  assert.equal(hook.value, true, "re-renders and enables editor as soon as the fold settles");
  source.set(true);
  assert.equal(hook.value, false);
  target = false;
  hook.rerender();
  assert.equal(hook.value, false);
  assert.equal(listeners.size, 0, "unsubscribes when no longer the rename target");
  hook.unmount();
});
