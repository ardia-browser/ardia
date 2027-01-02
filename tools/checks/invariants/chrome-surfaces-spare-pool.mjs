import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const body = (path, name, filter = () => true) => {
  const fn = rustFns(maskLiterals(production(read(path)))).find(
    (item) => item.name === name && filter(item),
  );
  assert.ok(fn, `${path}: missing ${name}`);
  return fn.body;
};

test("ChromeSurfaces caps spares by transaction mode and drops them unconditionally on park", () => {
  const metal = "third_party/gpui/gpui_apple/src/metal_renderer.rs";
  assert.match(
    body(metal, "spare_limit"),
    /if self\.transactional\.get\(\) \{\s*MAX_CHROME_SPARES\s*\} else \{\s*IDLE_CHROME_SPARES\s*\}/,
  );
  assert.match(
    body(metal, "set_transactional"),
    /self\.transactional\.set\(transactional\);[\s\S]*?frame\.spares\.truncate\(IDLE_CHROME_SPARES\)/,
  );
  assert.match(
    body(metal, "set_presents_with_transaction"),
    /self\.chrome_surfaces\s*\.set_transactional\(presents_with_transaction\)/,
  );
  const present = body(metal, "present_frame");
  assert.match(present, /let limit = self\.spare_limit\(\);/);
  assert.doesNotMatch(
    present,
    /MAX_CHROME_SPARES/,
    "present_frame must use spare_limit() instead of hardcoding MAX_CHROME_SPARES",
  );
  assert.match(
    present,
    /!ChromeImage::fits_layer\(&old\.texture, &frame\.image\.layer\)[\s\S]*?frame\.spares\.len\(\) < limit[\s\S]*?frame\.spares\.truncate\(limit\)/,
  );
  assert.match(
    body(metal, "set_drawable_size"),
    /if clear_layers && !self\.is_apple_gpu \{\s*self\.release_chrome_surfaces\(\);\s*\} else \{\s*self\.chrome_surfaces\.drop_spares\(\);\s*\}\s*self\.set_purgeable_volatile\(\)/,
  );
  assert.match(
    body(metal, "draw"),
    /DisplayLinkMode::Detached => \{\s*if let Some\(target\) = self\.chrome_frame_target\(\) \{\s*target\s*\} else \{/,
  );
});

test("macOS frame_drawable skips CAMetalLayer::nextDrawable when ChromeSurfaces provides the frame target", () => {
  const frameDrawable = "third_party/gpui/gpui_macos/src/window/frame_drawable.rs";
  assert.match(
    body(frameDrawable, "chrome_frame_target"),
    /!live\s*&& state\.pending_drawable_size\.is_none\(\)\s*&& !state\.drawable_parking\.is_parked\(\)[\s\S]*?state\.renderer\.chrome_frame_target\(\)/,
  );
  assert.match(
    body(frameDrawable, "prefetch", (item) => item.body.includes("MacWindowState")),
    /chrome_frame_target\(state, state\.native_window\(\)\.inLiveResize\(\)\)\.is_some\(\)[\s\S]*?should_prefetch_layer\(/,
  );
  assert.match(
    body(frameDrawable, "layer_to_fetch"),
    /chrome_frame_target\(state, state\.native_window\(\)\.inLiveResize\(\)\)[\s\S]*?FetchPlan::Chrome => Fetch::Skip \{\s*drawable: FrameDrawable::Acquired\(chrome\.unwrap\(\)\),\s*cancel: true,\s*\}/,
  );
  assert.match(
    body(frameDrawable, "next_drawable"),
    /should_prefetch_startup\(\s*state\.renderer\.uses_chrome_surfaces\(\),\s*chrome_frame_target\(&state, live\)\.is_some\(\),?\s*\)/,
  );
  assert.match(
    body(frameDrawable, "draw_into"),
    /renderer\.set_frame_target\(Some\(target\)\);[\s\S]*?renderer\.set_frame_target\(None\);/,
  );
});
