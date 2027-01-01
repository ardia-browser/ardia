import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { FEATURE_CATEGORIES, FEATURE_STATS, FEATURES, START_HERE_FEATURES } from "./features.ts";

test("every feature has a unique, URL-safe anchor and a category on the wall", () => {
  const categories = new Set(FEATURE_CATEGORIES.map(({ id }) => id));
  assert.equal(categories.size, 9);
  assert.equal(categories.size, FEATURE_CATEGORIES.length);
  const slugs = new Set<string>();
  for (const { slug, category } of FEATURES) {
    assert.match(slug, /^[a-z0-9-]+$/);
    assert.ok(!slugs.has(slug), slug);
    slugs.add(slug);
    assert.ok(categories.has(category), slug);
  }
});

test("feature cards have copy, actionable steps and supported platforms", () => {
  const platforms = new Set(["mac", "windows", "linux", "iphone", "android"]);
  for (const { slug, title, summary, description, howTo, platforms: supported } of FEATURES) {
    assert.ok(howTo.length > 0, slug);
    for (const value of [title, summary, description, ...howTo]) assert.ok(value.trim(), slug);
    assert.ok(supported.length > 0, slug);
    assert.equal(new Set(supported).size, supported.length, slug);
    for (const platform of supported) assert.ok(platforms.has(platform), slug);
  }
});

test("Start Here follows the five-feature tour independently of grid order", () => {
  assert.deepEqual(START_HERE_FEATURES.map(({ slug }) => slug), [
    "spaces", "command-bar", "split-view", "little-ardia", "peek",
  ]);
  assert.deepEqual(START_HERE_FEATURES.map(({ startHereOrder }) => startHereOrder), [1, 2, 3, 4, 5]);
  assert.equal(FEATURES.filter((item) => item.startHereOrder !== undefined).length, 5);
});

test("every filmed card has complete media and every Start Here card has a full guide", () => {
  const filmed = FEATURES.filter((item) => item.clip || item.poster || item.clipAlt);
  assert.ok(filmed.length >= 3);
  for (const item of filmed) {
    assert.equal(item.clip, `/feature-clips/${item.slug}.mp4`, item.slug);
    assert.equal(item.poster, `/feature-clips/${item.slug}.webp`, item.slug);
    assert.ok(item.clipAlt?.trim(), item.slug);
    assert.ok(existsSync(new URL("../../public" + item.clip, import.meta.url)), item.slug);
    assert.ok(existsSync(new URL("../../public" + item.poster, import.meta.url)), item.slug);
  }
  for (const item of START_HERE_FEATURES) {
    assert.ok(item.clip && item.poster && item.clipAlt?.trim(), item.slug);
    assert.ok(item.settingsPath && item.shortcuts?.length && item.since && item.docsHref, item.slug);
    assert.ok(item.howTo.length >= 3 && item.howTo.length <= 4, item.slug);
  }
});

test("wall counters match the cards and every category has features", () => {
  assert.equal(FEATURE_STATS.total, FEATURES.length);
  assert.equal(FEATURE_STATS.clips, FEATURES.filter((item) => item.clip).length);
  assert.equal(FEATURE_STATS.hiddenGems, FEATURES.filter((item) => item.hiddenGem).length);
  for (const { id } of FEATURE_CATEGORIES) {
    const count = FEATURES.filter((item) => item.category === id).length;
    assert.ok(count > 0, id);
    assert.equal(FEATURE_STATS.byCategory[id], count, id);
  }
});

test("guide links resolve to published Ardia docs sources", () => {
  const docs = new URL("../../../docs/docs/", import.meta.url);
  const prefix = "https://ardia.dev/docs/";
  for (const { slug, docsHref } of FEATURES) {
    if (docsHref === undefined) continue;
    assert.ok(docsHref.startsWith(prefix), slug);
    const path = docsHref.slice(prefix.length).split("#")[0];
    assert.ok(existsSync(new URL(`${path}.mdx`, docs)) || existsSync(new URL(`${path}/index.mdx`, docs)), slug);
  }
});

test("catalog shortcuts for desktop commands agree with Ardia’s shipped bindings", () => {
  const file = new URL("../../../../crates/state/src/shortcuts/shipped_keys.json", import.meta.url);
  const { keys } = JSON.parse(readFileSync(file, "utf8"));
  const commands = {
    spaces: "nextProfile",
    "split-view": "openSplitPane",
    "command-bar": "focusCommandBar",
    "little-ardia": "newLittleArdia",
    "horizontal-tabs": "toggleTabLayout",
    "auto-hide-tabs": "toggleSidebar",
    "pinned-tabs": "togglePinnedRow",
    "return-to-pin": "returnToPinnedUrl",
    "group-new-tab": "newTabInGroup",
    "clear-tabs": "closeAllTabs",
    "clean-up": "cleanUpTabs",
    "reopen-tabs": "reopenClosedTab",
    "search-tabs": "searchTabs",
    history: "showHistory",
    "find-in-page": "findInPage",
    downloads: "downloads",
    "developer-tools": "devTools",
    bookmarks: "toggleBookmarksBar",
    reader: "toggleReader",
    "element-zap": "hideElement",
    zoom: "zoomReset",
    "private-browsing": "newIncognitoWindow",
    "clear-data": "clearBrowsingData",
    "clean-link": "copyUrl",
  };
  for (const [slug, command] of Object.entries(commands)) {
    const shortcut = FEATURES.find((item) => item.slug === slug)?.shortcuts?.[0];
    assert.ok(shortcut?.pc, slug);
    assert.equal(keys.mac[shortcut.mac.join("")], command, slug);
    for (const os of ["windows", "linux"]) {
      assert.equal(keys[os][shortcut.pc.join("+")], command, slug + " on " + os);
    }
  }
});
