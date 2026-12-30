import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const faviconLinks = "engine/desktop/src/ardia/desktop/renderer/favicon_links.js";

function pageWithIcons(icons, initial = true) {
  const reports = [];
  let changed, watched;
  const window = {
    addEventListener() {},
    setTimeout(fn) { fn(); },
    MutationObserver: class {
      constructor(callback) { changed = callback; }
      observe(head, options) { watched = options.attributeFilter; }
    },
  };
  window.top = window;
  const links = icons.map(([name, sizes, media]) => ({
    nodeName: "LINK", rel: "icon", href: `https://ball.example/${name}`, sizes, media,
    getAttribute(key) { return this[key] ?? null; },
  }));
  const location = { protocol: "https:", origin: "https://ball.example" };
  const document = { head: { querySelectorAll: () => links }, readyState: "complete" };
  runInNewContext(read(faviconLinks), { window, document, location })((url) => reports.push(url), initial);
  const change = (at, attributeName, value) => {
    const target = links[at];
    const oldValue = target[attributeName];
    target[attributeName] = value;
    if (watched.includes(attributeName)) changed([{ type: "attributes", target, attributeName, oldValue }]);
  };
  const names = () => reports.splice(0).map((url) => url.replace("https://ball.example/", ""));
  const swap = (at, name) => change(at, "href", `https://ball.example/${name}`);
  return { names, swap, change };
}

test("a WebKit tab doesn't take a page's smallest icon because it is listed last", () => {
  const listed = [["favicon.ico"], ["32.png", "32x32"], ["16.png", "16x16"]];
  for (const [icons, expected] of [
    [listed, "32.png"],
    [[["many.ico", "16x16 32X32 128x128"], ["48.png", "48x48"], ["16.png", "16x16"]], "many.ico"],
    [[["32.png", "32x32"], ["wide.png", "64x16"], ["16.png", "16x16"]], "32.png"],
    [[["32.png", "32x32"], ["wide.png", "64x16"]], "32.png"],
    [[["32.png", "32x32"], ["also32.png", "32x32"], ["16.png", "16x16"]], "also32.png"],
    [[["32.png", "32x32"], ["mixed.svg", "16x16 any"]], "mixed.svg"],
    [[["invalid.png", "32x32oops 48x0"], ["16.png", "16x16"]], "16.png"],
    [[["16.png", "16x16"], ["32.png", "32x32"]], "32.png"],
    [[["512.png", "512x512"], ["48.png", "48x48"], ["16.png", "16x16"]], "48.png"],
    [[["24.png", "24x24"], ["16.png", "16x16"]], "24.png"],
    [[["many.ico", "16x16 32x32 48x48"], ["16.png", "16x16"]], "many.ico"],
    [[["32.png", "32x32"], ["512.png", "512x512"]], "512.png"],
    [[["32.png", "32x32"], ["plain.ico"]], "plain.ico"],
    [[["any.svg", "any"], ["16.png", "16x16"]], "16.png"],
    [[["dark.png", "32x32", "(prefers-color-scheme: dark)"], ["16.png", "16x16"]], "16.png"],
  ]) assert.deepEqual(pageWithIcons(icons).names(), [expected], JSON.stringify(icons));
});

test("an icon the page swaps in later still shows, and Chromium tabs keep reporting the last link", () => {
  const listed = [["32.png", "32x32"], ["16.png", "16x16"]];
  const page = pageWithIcons(listed);
  assert.deepEqual(page.names(), ["32.png"]);
  page.swap(1, "unread.png");
  assert.deepEqual(page.names(), ["unread.png"]);
  page.swap(1, "16.png");
  assert.deepEqual(page.names(), ["32.png"]);
  const chromium = pageWithIcons(listed, false);
  assert.deepEqual(chromium.names(), []);
  chromium.swap(0, "32-new.png");
  assert.deepEqual(chromium.names(), ["16.png"]);
});

test("only WebKit reconsiders the initial icon when its size or media changes", () => {
  for (const initial of [true, false]) {
    const page = pageWithIcons([["32.png", "32x32"], ["16.png", "16x16"]], initial);
    assert.deepEqual(page.names(), initial ? ["32.png"] : []);
    page.change(0, "media", "(prefers-color-scheme: dark)");
    page.change(0, "media", "");
    page.change(1, "sizes", "32x32");
    assert.deepEqual(page.names(), initial ? ["16.png", "32.png", "16.png"] : []);
  }
});
