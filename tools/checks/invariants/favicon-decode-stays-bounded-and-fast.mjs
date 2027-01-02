import assert from "node:assert/strict";
import { test } from "node:test";
import { allFiles, app, functionBody, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const FAVICONS = `${app}/favicons.rs`;
const WEB_IMAGE = `${ui}/primitives/web_image.rs`;
const WEB_IMAGE_MACOS = `${ui}/primitives/web_image/macos.rs`;
const IPHONE_WEB_IMAGE = "apps/ios/ArdiaUI/Sources/ArdiaDesign/Components/WebImage.swift";
const IPHONE_TAB_PICTURES = "apps/ios/ArdiaUI/Sources/ArdiaDesign/Snapshots/TabThumbnails.swift";
const ANDROID_READER_IMAGES = "apps/android/app/src/main/kotlin/com/ardia/android/reading/ReaderImages.kt";
const ANDROID_TAB_PICTURES = "apps/android/app/src/main/kotlin/com/ardia/android/browse/TabPictures.kt";
const ANDROID_FAVICONS = "mobile/shared/android/src/main/java/com/ardia/design/FaviconPixels.kt";
const IPHONE_SHARE_ICON = "apps/ios/Extensions/Share/SharePreviewIcon.swift";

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

  const macThumbnail = functionBody(production(source(WEB_IMAGE_MACOS)), "thumbnail");
  assert.ok(macThumbnail, "the macOS thumbnail exists");
  assert.match(
    macThumbnail,
    /if\s+!\s*has_alpha\s*\|\|\s*width\.max\(height\)\s*<=\s*max_side\s*\{\s*scaled_by_image_io\(&source,\s*max_side\)/,
    "ImageIO darkens soft edges when it shrinks an image with alpha, so only opaque or already small images may be scaled by it",
  );
  assert.equal(
    macThumbnail.match(/scaled_by_image_io\(&source,\s*max_side\)/g)?.length,
    1,
    "no other branch may let ImageIO shrink an image to max_side",
  );
  assert.match(
    macThumbnail,
    /CGContextSetInterpolationQuality\(context\.0,\s*INTERPOLATION_MEDIUM\)/,
    "the macOS downscale must average premultiplied pixels like downscale_rgba",
  );

  const iphone = source(IPHONE_WEB_IMAGE);
  assert.match(
    iphone,
    /guard\s+hasAlpha,\s*max\(width,\s*height\)\s*>\s*maxSide,\s*let\s+sampling\s*=\s*sampling\(width:\s*width,\s*height:\s*height,\s*mostDrawn:\s*mostDrawn\)\s*else\s*\{\s*return\s+scaledByImageIO\(/,
    "on iPhone too, ImageIO may scale only images that are opaque, already small or too large to draw within the pixel limit",
  );
  assert.equal(iphone.match(/\bscaledByImageIO\(/g)?.length, 2, "no other iPhone branch may let ImageIO shrink an image");
  assert.match(
    iphone,
    /kCGImageSourceSubsampleFactor:\s*sampling\b/,
    "a transparent image too large to draw whole must be read at a fraction of its size, or it can end the Share extension",
  );
  assert.match(iphone, /\.interpolationQuality\s*=\s*\.medium/, "the iPhone downscale must average premultiplied pixels");
  assert.match(
    iphone,
    /if\s+largest\.isHeavy\s*\{\s*return\s+await\s+LargePictures\.shared\.shrink\(/,
    "a page can show many large transparent pictures at once, so the iPhone must decode those one at a time",
  );
  assert.match(
    iphone,
    /max\(width,\s*height\)\s*<=\s*largestSide,\s*fitsInApp\(data,\s*type,\s*properties,\s*pixels:\s*width\s*\*\s*height\)\s*else\s*\{\s*return\s+nil\s*\}\s*return\s*\(index,\s*max\(width,\s*height\),\s*isDecodedAlone\(/,
    "ImageIO decodes some formats whole, so the iPhone must check their decoded size and take large ones one at a time",
  );
  assert.match(
    iphone,
    /fitsInExtension\(data,\s*type,\s*properties\)\s*else\s*\{\s*return\s+nil\s*\}\s*return\s+shrink\([^)]*mostDrawn:\s*mostDrawnPixelsInExtension\)/,
    "the Share extension has little memory, so its preview must check the decoded size first and use the lower pixel limit",
  );
  assert.match(
    iphone,
    /if\s+isAnimated\(properties\)\s*\{\s*return\s+type\s*==\s*\.webP\s*\?\s*16\s*:\s*8\s*\}[^}]*?guard\s+type\s*==\s*\.png\s*\|\|\s*\(type\s*==\s*\.webP\s*&&\s*isLossyWebP\(file\)\),\s*!hasAlpha,[^}]*\{\s*return\s+8\s*\}/,
    "ImageIO decodes an animated WebP at 16 bytes a pixel and a lossless one at 8, which it reports like a lossy one, so only a file known to be lossy may count as 4",
  );
  assert.match(
    iphone,
    /"VP8 "\.utf8\)\s*\{\s*return\s+true\s*\}[\s\S]*?"VP8L"\.utf8\)\s*\{\s*return\s+false\s*\}[\s\S]*?\}\s*return\s+false\s*\}/,
    "a WebP must count as lossless unless its first picture is lossy",
  );
  assert.match(
    iphone,
    /kCGImagePropertyPNGInterlaceType\]\s+as\?\s+Int\s*==\s*0\s*&&\s*!isAnimated\(properties\)/,
    "ImageIO decodes an animated PNG whole, so it must not count as read in pieces",
  );
  assert.doesNotMatch(
    iphone,
    /public\s+static\s+func\s+shrink\(/,
    "other modules must not reach WebImage.shrink, which has no limit on the decoded size",
  );
  assert.equal(
    source(IPHONE_SHARE_ICON).match(/\bWebImage\.extensionThumbnail\(/g)?.length,
    2,
    "the Share preview must shrink both files and bitmaps within the extension's memory limit",
  );
  assert.match(
    iphone,
    /guard\s+fitsInExtension\(width:\s*image\.width,\s*height:\s*image\.height,\s*bytesPerPixel:\s*bytesPerPixel\)\s*else\s*\{\s*return\s+nil\s*\}\s*return\s+drawn\(/,
    "a bitmap must be measured before it is drawn, which can decode it whole",
  );
  assert.deepEqual(
    allFiles("apps/ios/Extensions", (path) => path.endsWith(".swift"))
      .filter((path) => /\bCGImageSourceCreate|\bUIImage\((?:data|contentsOfFile):|\.(?:png|jpeg|heic)Data\(/.test(source(path))),
    [],
    "an extension must shrink pictures with WebImage.extensionThumbnail; decoding or encoding one itself has no memory limit",
  );
  assert.deepEqual(
    ["apps/ios/App", "apps/ios/ArdiaRuntime/Sources", "apps/ios/ArdiaUI/Sources", "apps/ios/Extensions"]
      .flatMap((folder) => allFiles(folder, (path) => path.endsWith(".swift")))
      .filter((path) => /\bCGImageSourceCreateThumbnailAtIndex\b/.test(source(path)))
      .sort(),
    [IPHONE_WEB_IMAGE, IPHONE_TAB_PICTURES],
    "iPhone code must shrink pictures with WebImage.shrink; only tab pictures, which are opaque, may use ImageIO directly",
  );

  const android = source(ANDROID_READER_IMAGES);
  assert.match(
    android,
    /\|\|\s*!fits\(bytes,\s*bounds\)\)\s*return@runCatching\s+null/,
    "Android decodes some formats whole, so Reader must check the decoded size first",
  );
  assert.match(
    android,
    /"image\/webp"\s*->\s*bytes\.getOrNull\(WEBP_KIND_AT\)\?\.toInt\(\)\s*==\s*' '\.code\s/,
    "Android reads only plain lossy WebP in pieces, so lossless, transparent and animated ones must keep the decoded size limit",
  );
  assert.match(
    android,
    /if\s*\(shown\.height\(\)\s*==\s*height\)[^\n]*\n\s*val\s+part\s*=\s*runCatching\s*\{\s*region\(bytes,\s*shown,\s*options\)/,
    "a tall lead image shows only its middle, so Android must decode only that part",
  );
  assert.match(
    android,
    /while\s*\(pixels\(width,\s*height,\s*options\.inSampleSize\)\s*>\s*mostShownPixels\(widest\)\)\s*options\.inSampleSize\s*\*=\s*2/,
    "a tall picture that can't be read in part must be sampled to what the screen shows",
  );
  assert.deepEqual(
    ["apps/android/app/src/main", "apps/android/engine/src/main", "mobile/shared/android/src/main"]
      .flatMap((folder) => allFiles(folder, (path) => /\.(?:kt|java)$/.test(path)))
      .filter((path) => /\bBitmapFactory\.decode(?:ByteArray|Stream)\b|\bBitmapRegionDecoder\.newInstance\b|\bImageDecoder\.decode/.test(source(path)))
      .sort(),
    [ANDROID_TAB_PICTURES, ANDROID_READER_IMAGES, ANDROID_FAVICONS],
    "Android code must decode web pictures with ReaderImages or FaviconPixels, which limit the decoded size",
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
    [
      WEB_IMAGE_MACOS,
      "if !has_alpha || width.max(height) <= max_side {",
      "if true {",
    ],
    [
      WEB_IMAGE_MACOS,
      "scaled_by_image_io(&source, width.max(height))?",
      "scaled_by_image_io(&source, max_side)?",
    ],
    [
      WEB_IMAGE_MACOS,
      "CGContextSetInterpolationQuality(context.0, INTERPOLATION_MEDIUM);",
      "",
    ],
    [
      IPHONE_WEB_IMAGE,
      "guard hasAlpha, max(width, height) > maxSide, let sampling",
      "guard false, let sampling",
    ],
    [
      IPHONE_WEB_IMAGE,
      "CGImageSourceCreateImageAtIndex(source, index, options).flatMap",
      "scaledByImageIO(source, index: index, maxSide: maxSide).flatMap",
    ],
    [
      IPHONE_WEB_IMAGE,
      "kCGImageSourceSubsampleFactor: sampling",
      "kCGImageSourceSubsampleFactor: 1",
    ],
    [
      IPHONE_WEB_IMAGE,
      "if largest.isHeavy { return await LargePictures.shared.shrink(data, index: largest.index, maxSide: shownSide) }",
      "",
    ],
    [
      IPHONE_WEB_IMAGE,
      "fitsInApp(data, type, properties, pixels: width * height)",
      "width * height <= mostPixels",
    ],
    [
      IPHONE_WEB_IMAGE,
      "isDecodedAlone(type, properties, pixels: width * height))",
      "false)",
    ],
    [
      ANDROID_READER_IMAGES,
      " || !fits(bytes, bounds)",
      "",
    ],
    [
      ANDROID_READER_IMAGES,
      "region(bytes, shown, options)",
      "null",
    ],
    [
      ANDROID_READER_IMAGES,
      "        while (pixels(width, height, options.inSampleSize) > mostShownPixels(widest)) options.inSampleSize *= 2\n",
      "",
    ],
    [
      IPHONE_WEB_IMAGE,
      "context.interpolationQuality = .medium",
      "",
    ],
    [
      IPHONE_WEB_IMAGE,
      ", mostDrawn: mostDrawnPixelsInExtension)\n  }\n\n  public",
      ")\n  }\n\n  public",
    ],
    [
      IPHONE_WEB_IMAGE,
      "      fitsInExtension(data, type, properties)\n",
      "      true\n",
    ],
    [
      IPHONE_WEB_IMAGE,
      "(type == .webP && isLossyWebP(file))",
      "type == .webP",
    ],
    [
      IPHONE_WEB_IMAGE,
      "if name.elementsEqual(\"VP8L\".utf8) { return false }",
      "if name.elementsEqual(\"VP8L\".utf8) { return true }",
    ],
    [
      IPHONE_WEB_IMAGE,
      "    if isAnimated(properties) { return type == .webP ? 16 : 8 }\n",
      "",
    ],
    [
      IPHONE_WEB_IMAGE,
      " && !isAnimated(properties)",
      "",
    ],
    [
      ANDROID_READER_IMAGES,
      "bytes.getOrNull(WEBP_KIND_AT)?.toInt() == ' '.code",
      "true",
    ],
    [
      IPHONE_WEB_IMAGE,
      "  static func shrink(",
      "  public static func shrink(",
    ],
    [
      IPHONE_SHARE_ICON,
      "WebImage.extensionThumbnail(data, maxSide: pixelSide)",
      "UIImage(data: data)?.cgImage",
    ],
    [
      IPHONE_SHARE_ICON,
      "shared.cgImage.flatMap { WebImage.extensionThumbnail($0, maxSide: pixelSide) }",
      "shared.pngData().flatMap { WebImage.extensionThumbnail($0, maxSide: pixelSide) }",
    ],
    [
      IPHONE_WEB_IMAGE,
      "guard fitsInExtension(width: image.width, height: image.height, bytesPerPixel: bytesPerPixel) else { return nil }",
      "",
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
