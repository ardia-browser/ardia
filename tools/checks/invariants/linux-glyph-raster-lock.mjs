import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read, rustFns } from "../../../scripts/lib/gpui-source.mjs";

test("Linux glyph rasterization releases the text system lock before swash draws", () => {
  const text = production(read("third_party/gpui/gpui_wgpu/src/cosmic_text_system.rs"));
  for (const [name, method] of [["glyph_raster_bounds", "raster_bounds"], ["rasterize_glyph", "rasterize"]]) {
    const body = rustFns(text).find((fn) => fn.name === name)?.body ?? "";
    assert.match(body, new RegExp(`let face = self\\.0\\.read\\(\\)\\.glyph_face\\(params\\);\\s*self\\.1\\.lock\\(\\)\\.${method}\\(&face,`), `${name} must copy the face under the read guard and drop the guard before drawing`);
  }
  assert.doesNotMatch(text, /\bScaleContext\b|\bRender::new\(/, "swash draws in fast/glyph_raster.rs, behind the rasterizer's own lock, never inside the locked text system state");
  const raster = production(read("third_party/gpui/gpui_wgpu/src/fast/glyph_raster.rs"));
  assert.doesNotMatch(raster, /CosmicTextSystem/, "the rasterizer must draw from its GlyphFace and never reach back into the locked state");
});
