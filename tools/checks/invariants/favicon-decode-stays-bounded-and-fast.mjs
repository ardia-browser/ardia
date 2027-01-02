import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const FAVICONS = `${app}/favicons.rs`;
const WEB_IMAGE = `${ui}/primitives/web_image.rs`;

function checkFaviconDecodePath(source) {
  const favicons = production(source(FAVICONS));
  assert.doesNotMatch(
    favicons,
    /\bRgba32FImage\b/,
    "favicon downscaling must not allocate a 16 MB float RGBA buffer",
  );
  assert.doesNotMatch(
    favicons,
    /\bFilterType::Lanczos3\b/,
    "favicon downscaling must not run a 96-tap scalar Lanczos3 filter",
  );

  const bounded = functionBody(favicons, "bounded_raster");
  assert.ok(bounded, "bounded_raster exists");
  assert.doesNotMatch(
    bounded,
    /\bdecoded_raster\s*\(\s*bytes\s*\)/,
    "bounded_raster must pass ICON_RASTER_SIDE instead of decoding at MAX_ICON_SIDE",
  );
  assert.match(
    bounded,
    /\bdecoded_raster\s*\(\s*bytes\s*,\s*ICON_RASTER_SIDE\s*\)/,
    "bounded_raster must decode raster favicons directly at ICON_RASTER_SIDE",
  );

  const themed = functionBody(favicons, "theme_for_bytes");
  assert.ok(themed, "theme_for_bytes exists");
  assert.doesNotMatch(
    themed,
    /\bdecode\s*\(\s*bytes\s*\)/,
    "theme_for_bytes must not decode raster favicons at MAX_ICON_SIDE",
  );
  assert.match(
    themed,
    /\bdecode_within\s*\(\s*bytes\s*,\s*THEME_ICON_SIDE\s*\)/,
    "theme_for_bytes must decode raster favicons at THEME_ICON_SIDE",
  );

  const webImage = production(source(WEB_IMAGE));
  const decodeBounded = functionBody(webImage, "decode_bounded");
  assert.ok(decodeBounded, "decode_bounded exists");
  const withoutOpaqueThumbnail = decodeBounded.replace(
    /if\s+!\s*decoded\.color\(\)\.has_alpha\(\)\s*\{[^}]*\.thumbnail_exact\s*\([^)]*\)[^}]*\}/,
    "",
  );
  assert.doesNotMatch(
    withoutOpaqueThumbnail,
    /\.thumbnail(?:_exact)?\s*\(/,
    "web_image::decode_bounded must only call thumbnail_exact on opaque images (!decoded.color().has_alpha())",
  );
  assert.match(
    decodeBounded,
    /\bdownscale_rgba\s*\(/,
    "web_image::decode_bounded must downscale alpha images through premultiplied downscale_rgba",
  );

  const floatLanczos = rust("crates").filter((path) => {
    const code = production(source(path));
    return /\bRgba32FImage\b/.test(code) && /\bFilterType::Lanczos3\b/.test(code);
  });
  assert.deepEqual(
    floatLanczos,
    [],
    "production crates must not combine Rgba32FImage with FilterType::Lanczos3",
  );
}

test("favicon decode stays bounded to target size and avoids Rgba32FImage + Lanczos3 (#20911)", () => {
  checkFaviconDecodePath(read);
  for (const [path, now, back] of [
    [
      FAVICONS,
      "ui::primitives::web_image::downscale_rgba(raster, width, height)",
      "let _ = (image::Rgba32FImage::new(width, height), image::imageops::FilterType::Lanczos3); raster.clone()",
    ],
    [
      FAVICONS,
      "decoded_raster(bytes, ICON_RASTER_SIDE)?",
      "decoded_raster(bytes)?",
    ],
    [
      FAVICONS,
      "decode_within(bytes, THEME_ICON_SIDE)",
      "decode(bytes)",
    ],
    [
      WEB_IMAGE,
      "if !decoded.color().has_alpha() {",
      "if true {",
    ],
    [
      WEB_IMAGE,
      "Some(downscale_rgba(&rgba, target_w, target_h))",
      "Some(decoded.thumbnail(max_side, max_side).to_rgba8())",
    ],
  ]) {
    assert.ok(read(path).includes(now), `${path}: ${now}`);
    assert.throws(
      () =>
        checkFaviconDecodePath((asked) =>
          asked === path ? read(asked).replace(now, back) : read(asked),
        ),
      assert.AssertionError,
      now,
    );
  }
});
