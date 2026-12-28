import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read, rust, ui } from "../lib/gpui-source.mjs";

const SHOWS_PAGES = /\bself\.natives\.attach\(/;

test("every window that shows pages draws the screen share picker and lets the keyboard answer it", () => {
  const sources = rust(ui).map((path) => [path, production(read(path))]);
  const windows = sources.filter(([, code]) => SHOWS_PAGES.test(code));
  assert.ok(windows.length >= 2, "the browser window and Little Ardia show pages");
  for (const [path, code] of windows) {
    assert.match(code, /\bmedia::share::window_picker\(&chrome\)/, `${path} shows pages, so a page there can ask to share: draw media::share::window_picker`);
    assert.match(code, /\.capture_key_down\(cx\.listener\(Self::share_picker_takes_key\)\)/, `${path} answers the picker's keys`);
    assert.match(code, /\bSelf::share_picker_keys_over_page\(window, cx\)/, `${path} lets the picker answer keys while the page has the keyboard, so Escape refuses instead of closing the page's window`);
  }
  const share = production(read(`${ui}/media/share.rs`));
  assert.match(share, /^fn share_picker\(/m, "only window_picker decides which page's request a window shows");
});
