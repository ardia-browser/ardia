import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";

register(new URL("../../../scripts/testing/loader.mjs", import.meta.url));
globalThis.__DEV__ = false;

const { useBrowser } = await import("../browser/store.ts");
const { engineProfile } = await import("../browser/model.ts");
const { chromeChanged } = await import("./liveTabs.ts");

const PROFILE = "work";
const WINDOW = "w1";

const tab = (id, extra = {}) => ({
  id,
  windowId: WINDOW,
  profileId: PROFILE,
  url: `https://example.com/${id}`,
  title: id,
  favicon: null,
  pin: null,
  muted: false,
  zoom: 1,
  customTitle: null,
  customIcon: null,
  pinnedUrl: null,
  page: { kind: "loaded", nav: { url: `https://example.com/${id}`, seq: 1 } },
  openerId: null,
  createdAt: 0,
  lastActiveAt: 0,
  ...extra,
});

function fixture(newTabPosition) {
  const base = useBrowser.getState();
  const profiles = { [PROFILE]: { id: PROFILE, name: "Work", color: "blue", icon: null, createdAt: 0 } };
  const tabs = {
    a: tab("a"),
    b: tab("b"),
    c: tab("c"),
    d: tab("d"),
    x: tab("x", { page: { kind: "adopted", adopt: "tab:9", nav: null } }),
  };
  const windows = {
    [WINDOW]: { id: WINDOW, kind: "main", profileId: PROFILE, tabIds: ["a", "b", "c", "d", "x"], activeTabIds: { [PROFILE]: "c" }, frame: null, createdAt: 0 },
  };
  const s = { ...base, profiles, tabs, windows, groups: {}, settings: { ...base.settings, newTabPosition } };
  const before = {
    strip: 1,
    window: 1,
    profile: engineProfile(s, PROFILE),
    tabs: [
      { key: "a", browser: 1, index: 0, active: false, pinned: false },
      { key: "b", browser: 2, index: 1, active: false, pinned: false },
      { key: "c", browser: 3, index: 2, active: true, pinned: false },
      { key: "d", browser: 4, index: 3, active: false, pinned: false },
    ],
  };
  const after = {
    ...before,
    tabs: [
      { key: "a", browser: 1, index: 0, active: false, pinned: false },
      { key: "b", browser: 2, index: 1, active: false, pinned: false },
      { key: "c", browser: 3, index: 2, active: false, pinned: false },
      { key: "x", browser: 5, index: 3, active: true, pinned: false },
      { key: "d", browser: 4, index: 4, active: false, pinned: false },
    ],
  };
  return { s, before, after };
}

const order = (s) => s.windows[WINDOW].tabIds;

test("an extension-created tab goes to the top when Add new tabs is At the top", () => {
  const { s, before, after } = fixture("top");
  const result = chromeChanged(s, before, after, { seen: new Set() });
  assert.deepEqual(order(result), ["x", "a", "b", "c", "d"]);
});

test("an extension-created tab keeps its neighbour placement at the bottom", () => {
  const { s, before, after } = fixture("bottom");
  const result = chromeChanged(s, before, after, { seen: new Set() });
  assert.deepEqual(order(result), ["a", "b", "c", "x", "d"]);
});
