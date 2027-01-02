import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
@testable import ArdiaDesign

@Suite struct WebImageTests {
  struct Pixel {
    var red = 0, green = 0, blue = 0, alpha = 0
  }

  static let ink = Pixel(red: 234, green: 51, blue: 35, alpha: 255)

  static func context(_ width: Int, _ height: Int, space: CFString = CGColorSpace.sRGB, alpha: CGImageAlphaInfo = .premultipliedLast) throws -> CGContext {
    let colors = try #require(CGColorSpace(name: space))
    return try #require(CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: colors, bitmapInfo: alpha.rawValue))
  }

  static func icon(_ width: Int, _ height: Int, space: CFString = CGColorSpace.sRGB, alpha: CGImageAlphaInfo = .premultipliedLast) throws -> CGImage {
    let context = try context(width, height, space: space, alpha: alpha)
    let colors = try #require(context.colorSpace)
    let fill = try #require(CGColor(colorSpace: colors, components: [CGFloat(ink.red) / 255, CGFloat(ink.green) / 255, CGFloat(ink.blue) / 255, 1]))
    context.setFillColor(fill)
    let (x, y) = (CGFloat(width) / 6, CGFloat(height) / 6)
    context.fillEllipse(in: CGRect(x: x, y: y, width: x * 4, height: y * 4))
    context.fill(CGRect(x: x, y: y, width: x, height: y))
    return try #require(context.makeImage())
  }

  static func encoded(_ images: [CGImage], as type: UTType = .png, orientation: Int = 1) throws -> Data {
    let data = NSMutableData()
    let destination = try #require(CGImageDestinationCreateWithData(data, type.identifier as CFString, images.count, nil))
    for image in images { CGImageDestinationAddImage(destination, image, [kCGImagePropertyOrientation: orientation] as CFDictionary) }
    #expect(CGImageDestinationFinalize(destination))
    return data as Data
  }

  static func pixels(_ image: CGImage) throws -> [Pixel] {
    let space = try #require(image.colorSpace?.name)
    let context = try context(image.width, image.height, space: space)
    context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    let bytes = UnsafeRawBufferPointer(start: try #require(context.data), count: image.width * image.height * 4)
    return stride(from: 0, to: bytes.count, by: 4).map { at in
      let alpha = Int(bytes[at + 3])
      let straight = { (channel: Int) in alpha == 0 ? 0 : min((Int(bytes[at + channel]) * 255 + alpha / 2) / alpha, 255) }
      return Pixel(red: straight(0), green: straight(1), blue: straight(2), alpha: alpha)
    }
  }

  static func darkened(_ image: CGImage) throws -> Int {
    let soft = try pixels(image).filter { (16..<255).contains($0.alpha) }
    #expect(!soft.isEmpty, "no soft edge to check")
    return soft.count { abs($0.red - ink.red) > 16 || abs($0.green - ink.green) > 16 || abs($0.blue - ink.blue) > 16 }
  }

  static func shrunk(_ data: Data, to side: Int) async throws -> CGImage {
    try #require(await WebImage.decode(data, shownSide: side, largestSide: WebImage.largestPictureSide))
  }

  @Test(arguments: [72, 96, 128, 180, 192, 256, 512, 1024], [32, 64])
  func softEdgesKeepTheirColor(side: Int, shown: Int) async throws {
    let image = try await Self.shrunk(Self.encoded([Self.icon(side, side)]), to: shown)
    #expect(image.width == shown && image.height == shown)
    #expect(try Self.darkened(image) == 0)
  }

  @Test(arguments: 1...8) func aTurnedIconShrinksUprightWithCleanEdges(orientation: Int) async throws {
    let data = try Self.encoded([Self.icon(384, 192)], as: .tiff, orientation: orientation)
    let image = try await Self.shrunk(data, to: 96)
    let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
    let upright = try #require(CGImageSourceCreateThumbnailAtIndex(source, 0, [
      kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: 384,
    ] as CFDictionary))
    let expected = try Self.context(upright.width / 4, upright.height / 4)
    expected.interpolationQuality = .medium
    expected.draw(upright, in: CGRect(x: 0, y: 0, width: expected.width, height: expected.height))
    #expect(image.width == expected.width && image.height == expected.height)
    let reference = try #require(expected.makeImage())
    let pairs = zip(try Self.pixels(image), try Self.pixels(reference))
    #expect(pairs.allSatisfy { abs($0.alpha - $1.alpha) <= 8 })
    #expect(try Self.darkened(image) == 0)
  }

  @Test func aSourceTooLargeToDrawWholeStillShrinksCleanly() async throws {
    let image = try await Self.shrunk(Self.encoded([Self.icon(6000, 3000)]), to: 120)
    #expect(image.width == 120 && image.height == 60)
    #expect(try Self.darkened(image) == 0)
  }

  @Test func manyLargeImagesAtOnceAllShrinkCleanly() async throws {
    let data = try Self.encoded([Self.icon(3000, 1500)])
    let loads = (0..<6).map { _ in Task { await WebImage.decode(data, shownSide: 120, largestSide: WebImage.largestPictureSide) } }
    for load in loads {
      let image = try #require(await load.value)
      #expect(try Self.darkened(image) == 0)
    }
  }

  @Test func noSourceIsDrawnAboveThePixelLimit() {
    #expect(WebImage.sampling(width: 4096, height: 4096) == 1)
    #expect(WebImage.sampling(width: 8000, height: 8000) == 2)
    #expect(WebImage.sampling(width: 32_768, height: 32_768) == 8)
    #expect(WebImage.sampling(width: 60_000, height: 60_000) == nil)
    #expect(WebImage.sampling(width: 7, height: 1_000_000_000) == nil)
    #expect(WebImage.sampling(width: .max, height: .max) == nil)
    #expect(WebImage.sampling(width: 2048, height: 2048, mostDrawn: WebImage.mostDrawnPixelsInExtension) == 1)
    #expect(WebImage.sampling(width: 4096, height: 4096, mostDrawn: WebImage.mostDrawnPixelsInExtension) == 2)
  }

  @Test func opaqueAndSmallImagesKeepTheirPixels() async throws {
    let opaque = try await Self.shrunk(Self.encoded([Self.icon(192, 192, alpha: .noneSkipLast)]), to: 64)
    #expect(opaque.width == 64)
    #expect(try Self.pixels(opaque).allSatisfy { $0.alpha == 255 })
    let small = try await Self.shrunk(Self.encoded([Self.icon(48, 48)]), to: 64)
    #expect(small.width == 48)
    #expect(try Self.darkened(small) == 0)
  }

  @Test func aWideColorIconKeepsItsColorSpace() async throws {
    let image = try await Self.shrunk(Self.encoded([Self.icon(192, 192, space: CGColorSpace.displayP3)]), to: 64)
    #expect(image.colorSpace?.name == CGColorSpace.displayP3)
    #expect(try Self.darkened(image) == 0)
  }

  @Test func theLargestFrameIsShown() async throws {
    let image = try await Self.shrunk(Self.encoded([Self.icon(32, 32), Self.icon(192, 192)], as: .tiff), to: 64)
    #expect(image.width == 64)
    #expect(try Self.darkened(image) == 0)
  }

  static func flat(_ width: Int, _ height: Int, indexed: Bool) throws -> CGImage {
    let rgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let space = indexed ? try #require(CGColorSpace(indexedBaseSpace: rgb, last: 1, colorTable: [0, 0, 0, 234, 51, 35])) : rgb
    let samples = indexed ? 1 : 3
    let provider = try #require(CGDataProvider(data: Data(count: width * height * samples) as CFData))
    return try #require(CGImage(
      width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 8 * samples, bytesPerRow: width * samples, space: space,
      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue), provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent))
  }

  static func encodedFlat(_ width: Int, _ height: Int, as type: UTType, indexed: Bool = false, interlaced: Bool = false) throws -> Data {
    let data = NSMutableData()
    let destination = try #require(CGImageDestinationCreateWithData(data, type.identifier as CFString, 1, nil))
    let png = [kCGImagePropertyPNGInterlaceType: interlaced ? 1 : 0]
    CGImageDestinationAddImage(destination, try flat(width, height, indexed: indexed), [kCGImagePropertyPNGDictionary: png] as CFDictionary)
    #expect(CGImageDestinationFinalize(destination))
    #expect(data.length < WebImage.mostFileBytesInExtension)
    let source = try #require(CGImageSourceCreateWithData(data, nil))
    let properties = try #require(CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])
    #expect(properties[kCGImagePropertyPixelWidth] as? Int == width, "ImageIO can't read the sample")
    return data as Data
  }

  @Test func aSmallFileThatDecodesPastTheShareMemoryGetsNoPreview() throws {
    for data in [
      try Self.encodedFlat(4200, 4200, as: .png, indexed: true),
      try Self.encodedFlat(4200, 4200, as: .png, interlaced: true),
      try Self.encodedFlat(3000, 3000, as: .gif),
    ] { #expect(WebImage.extensionThumbnail(data, maxSide: 120) == nil) }
  }

  @Test func largePhotosAndLongScreenshotsKeepTheirSharePreview() throws {
    for (data, width, height) in [
      (try Self.encodedFlat(9000, 6000, as: .jpeg), 120, 80),
      (try Self.encodedFlat(1290, 12_000, as: .png), 13, 120),
      (try Self.encodedFlat(1290, 12_000, as: .png, indexed: true), 13, 120),
    ] {
      let image = try #require(WebImage.extensionThumbnail(data, maxSide: 120))
      #expect(image.width == width && image.height == height)
    }
  }

  @Test(arguments: [512, 4096]) func aTransparentSharePreviewKeepsCleanEdges(side: Int) throws {
    let image = try #require(WebImage.extensionThumbnail(Self.encoded([Self.icon(side, side)]), maxSide: 120))
    #expect(image.width == 120 && image.height == 120)
    #expect(try Self.darkened(image) <= (side > 2048 ? 4 : 0))
  }

  static func fixture(_ deflated: String) throws -> Data {
    let data = try #require(Data(base64Encoded: deflated))
    return try (data as NSData).decompressed(using: .zlib) as Data
  }

  static let onePieceHEIC = "7dK/L0NBHADw770Lr+LnQGOQ0EpEhKHxD7zQiMHAIpGIvLZavXiPSzWCqaSJMKFJhRhKMFiIsVMlYmAmxMIiEj/SsQPh+9oydPGtxOZyP75397l37+49AGgIhGdl0C98gMkUAZcVm8ITAGBu0x/2QC45gqNGKB+DFL4wFKQqKcJmNmJYnMKYzD7SrWGfZYeDuRZAvcGqWYiJwLevw45fyfeC0z6XFZ4KGZLY7gvpm8R2Die6GZffe8bT8PaeyQBUcx0X1musgn18WIDDilVhjicVzYOTHV2MFcwkmNGkXA9N7K5tPtw5EqmINZqtol5cobrZSejIq+FGtWJK+nN7luu5AjVSzAhrhNtsNmzsQppft4VH5vMK7qLem6MevCv1spUdltQMG+nkrXF8/nSQT2J/syDr747mzPaAtlXmGonm3/SHrFbsLOjtS7F+GuewHonVjaepGnpTi2TL8eRFYBhMFaFL+4rAjbIIvBqhY3ZIt9xJtqXPZFr5SKa19Fto0cm0M0GmAxqZTtP/hQ369zqh0xcyZY1kOUaWe2T5RJVKG1mGyDJJlg9Uye1k2UOWc2S5TJbHZHn2B/LqD+Trv/ylZBef"
  static let tiledHEIC = "7ZbNT2NVGIfP7e0npbSlFCil0NJC+W5LKV/lo0U0bIiTUaMSM0IKDNe0Q604wYWRiRiiY+K4MLrQZEY3bsy40DgTMKILNY5xoZuJG11MJmPcTEyMmDCD575vz1XHd+EfcJq2v/M8vYVfb885t4yx2Nrmc+X1Va3A+K2kraUWtBOVkra8tqDNz6J3zZZWN5cZ3iLrK8VKdczKWmGT3XOLrWhn1ni2rlRW16pO4Y/aZyvFcHVcV9Y2S/BKnjFLQcN3ADE/h1WTfhw/cv1sIcX+JU2UVClppqSFklZK2ihpp6SDkjWUdFKylpIuStZR0k1JDyW9lKynpI+SDZT0U7KRkk2UbKZkgJItlAxSspWSIUq2UbKdkmFKRijZQckoJWOU7KRkFyXjlOymZA8leynZR8l+Sg5QcpCSCUomKZmi5BAl05QcpmSGkiOUHKXkGCXHKTlBySwlJyk5RclpSs5QMvdfCbvp6Yq2og/f0v7ejF9d0Uqn+Ys52E1Vvk9a+A5o43ubg+9aTr4fufhO4+Z7iJfvDj6+7v18RTfxtRrgqzDI11eIr5x2viYifLZH+Tzu5DM0zudeD59VfXy+DPCZkODfcYp/e2n+vWT4GR/l53Kcn6Us//xT/JPN6J1NV7Rypcw7XdfKhQ2evsJGsXKmUNzizUzMuq1fNwrFosau6YezBu2Z8ip+ClP18U/nqT6YQ6tswIXJU9a2NH2g2u12/YLFz9J9iqr/yw/hLYu32dGdw0PGnOpFfZPKKbXK8bF+gKofoer3xXLskr6yZxXlnhcumk1s+7Hdq42PjJpMVrb9rn41mFMOlk9+PfcQP/EK/1wlceXMM8X84jnTLjNhqBhmDAuGFcOGYcdwYNRgODFqMVwYdRhuDA+GF6Mew4fRgOHHaMRowmjGCGC0YAQxWjFCGG0Y7RhhjAhGB0YUI4bRidGFEcfoxujB6MXow+jHGMAYxEhgJDFSGEMYaYxhjAzGCMYoxhjGOMYERhZjEmMKYxpjBiOHkbecM5mtL+nzSltZ5hPMZvPAhDOHteJGQf9lMwffs/jR4zrL81OcpzrXpYFVg28DmwW7PwC2CPY8BWwV7I0D2wy+AWwXXH8J2CHYdwq4RnBDENhp8HXgWsH+N4BdghtPAtcJbnIDuw3+FtgjuPllYK/gwAPA9YJbVGCfwQfADYKDzwP7BbdOADca/Adwk+DQR8DNgtueBg4Ibh8EbjH4V+Cg4PD7wK2CI6vAIcEdHcBtBv8E3C44+jZwWHDsceCI4M5G4A6DfwCOCu66ABwTHF8A7hTcXQPcZfBXwHHBPTvA3YJ788A9Bt8F7hXctwfcJ7h/C7hf8EAGeMDg34AHBQ9eBk4IThSBk4KTPcApg28CDwlOvQecFjy0BDwsOB0Czhj8I/CI4OE3gUcFZx4GHhM84gUeN/g74AnBo+eBs4LH5oEnBY9bgKcM/gJ4WvDEC8AzgrOTwDmD/wTGHUCp7vv66lRKsF/ot8QJ/nS1W7m843w0c37x+53wl6mlfMu14zu/sKNbe58cvnb0Te/e50nW+/PYzXduHN+fV3cjvJd5P/CZlpt58tYyXzSq8rojc+XUpm1bvw7VX1Cn7/4OQ/bggWU+V70+zR5UB/yeWRJj2351pGSrA0+yOtjHv2EZhoiGIV4BqXysP1uekOVleVlelpflZXlZXpaX5WV5WV6Wl+VleVlelpflZXlZXpaX5WV5WV6Wl+VleVlelpflZXlZXpaX5WV5WV6Wl+VleVlelpflZXlZXpaX5WX5/1n+Lw=="
  static let oneBitPNG = "7dzPS9NxHMfx93ezGGtihOkYRiYYTRPGmlGBsdrX1tepTJ1SYfCd28r1w9m3ix4ilYnKdhiDQChhBAZdOopdYpCCRUEgBF3Ew+jkYNSlS9C+h+ofiDr0PHz4PHi9T+/3H/BaCvcHa+0uu4jUapfVQZFmm/mUaiCrw513q99GMhAI3w4EA6k7KWNoMhpL9CYnElEjaESnRZyPYrreq508sRU9pOtb79vdRp2RzS5mB/WHxaItreeWR0d3nQd3rWOvxyOVskstJ67nri5/mVJCPbfueXM7lo3km33drQ5H1utfM6Y1ZbEs8Ux8oeas9dMx/+mjkS5b5Vv88+rxBvd6Y+tIfrwjGs5fG7A8Xfl6oC3j3T7VU980+yo0XHkX+rg94PF6fDFd5g+rnS2OfCjztnDJM5eWxy0dL8+PNI1V9zmTuKLd6OuTtqptoiwkpaYqc2OXubVYCpafSbOtYP1tc7j3rDQh4hdNvRCZUvY+zJrhTOH780Z32m7d73B69OKMAgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgL8GX+JXFwAHAQAAAP5vrB8512DWAjlLqa6llfkclwEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD+DTZ3SpMidffNLgAOAgAAAAAAAAAA/Fk8sSo3c6I88K0NmZU7Wne/+uKiPvcD"

  @Test func realFilesReportHowTheyAreRead() throws {
    for (deflated, type, side) in [(Self.onePieceHEIC, UTType.heic, 2912), (Self.oneBitPNG, .png, 8200)] {
      let data = try Self.fixture(deflated)
      let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
      let properties = try #require(CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])
      #expect(CGImageSourceGetType(source) as String? == type.identifier && properties[kCGImagePropertyPixelWidth] as? Int == side)
      #expect(WebImage.extensionThumbnail(data, maxSide: 120) == nil)
    }
    let tiled = try #require(WebImage.extensionThumbnail(Self.fixture(Self.tiledHEIC), maxSide: 120))
    #expect(tiled.width == 120 && tiled.height == 120)
  }

  @Test func aPictureSharedAsABitmapIsMeasuredByItsPixels() throws {
    let photo = try #require(WebImage.extensionThumbnail(Self.icon(4032, 3024, alpha: .noneSkipLast), maxSide: 120))
    #expect(photo.width == 120 && photo.height == 90)
    let icon = try #require(WebImage.extensionThumbnail(Self.icon(512, 512), maxSide: 120))
    #expect(try Self.darkened(icon) == 0)
    #expect(WebImage.extensionThumbnail(try Self.icon(4097, 4097), maxSide: 120) == nil)
    let wide = try Self.deep(2048, 2048)
    #expect(wide.bitsPerPixel == 64)
    #expect(WebImage.extensionThumbnail(wide, maxSide: 120)?.width == 120)
    #expect(WebImage.extensionThumbnail(try Self.deep(3000, 3000), maxSide: 120) == nil)
    let source = try #require(CGImageSourceCreateWithData(Self.encodedFlat(3000, 3000, as: .gif) as CFData, nil))
    #expect(WebImage.extensionThumbnail(try #require(CGImageSourceCreateImageAtIndex(source, 0, nil)), maxSide: 120) == nil)
  }

  static func deep(_ width: Int, _ height: Int) throws -> CGImage {
    let info = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder16Little.rawValue
    let space = try #require(CGColorSpace(name: CGColorSpace.extendedLinearSRGB))
    let context = try #require(CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 16, bytesPerRow: 0, space: space, bitmapInfo: info))
    return try #require(context.makeImage())
  }

  nonisolated struct Source: Sendable, CustomTestStringConvertible {
    var name: String
    var type: UTType
    var side: Int
    var fits: Bool
    var depth = 8
    var hasAlpha = false
    var isIndexed = false
    var isGray = false
    var interlace = 0
    var tile: Int?
    var isLosslessWebP = false

    var testDescription: String { "\(name), \(side) px" }
    var properties: [CFString: Any] {
      var all: [CFString: Any] = [
        kCGImagePropertyPixelWidth: side, kCGImagePropertyPixelHeight: side, kCGImagePropertyDepth: depth, kCGImagePropertyHasAlpha: hasAlpha,
        kCGImagePropertyIsIndexed: isIndexed, kCGImagePropertyPNGDictionary: [kCGImagePropertyPNGInterlaceType: interlace],
        kCGImagePropertyColorModel: isGray ? kCGImagePropertyColorModelGray : kCGImagePropertyColorModelRGB,
      ]
      if let tile { all[kCGImagePropertyTIFFDictionary] = [kCGImagePropertyTIFFTileWidth: tile, kCGImagePropertyTIFFTileLength: tile] }
      return all
    }
  }

  nonisolated static let sources = [
    Source(name: "JPEG", type: .jpeg, side: 16_000, fits: true),
    Source(name: "JPEG past the side limit", type: .jpeg, side: 40_000, fits: false),
    Source(name: "empty JPEG", type: .jpeg, side: 0, fits: false),
    Source(name: "PNG", type: .png, side: 16_000, fits: true),
    Source(name: "transparent PNG", type: .png, side: 16_000, fits: true, hasAlpha: true),
    Source(name: "transparent PNG past 8x", type: .png, side: 20_000, fits: false, hasAlpha: true),
    Source(name: "indexed PNG", type: .png, side: 4096, fits: true, isIndexed: true),
    Source(name: "indexed PNG", type: .png, side: 4097, fits: false, isIndexed: true),
    Source(name: "1-bit transparent PNG", type: .png, side: 8000, fits: false, depth: 1, hasAlpha: true),
    Source(name: "1-bit gray PNG", type: .png, side: 8000, fits: true, depth: 1, isGray: true),
    Source(name: "1-bit gray PNG", type: .png, side: 16_000, fits: false, depth: 1, isGray: true),
    Source(name: "interlaced PNG", type: .png, side: 8000, fits: false, interlace: 1),
    Source(name: "interlaced 16-bit PNG", type: .png, side: 4096, fits: false, depth: 16, interlace: 1),
    Source(name: "tiled HEIC", type: .heic, side: 8000, fits: true, tile: 512),
    Source(name: "one-piece HEIC", type: .heic, side: 4096, fits: false, tile: 4096),
    Source(name: "HEIC without a tile size", type: .heic, side: 4096, fits: false),
    Source(name: "HEIF, which can hold AV1", type: .heif, side: 8000, fits: false),
    Source(name: "opaque WebP", type: .webP, side: 4096, fits: true),
    Source(name: "lossless WebP", type: .webP, side: 2896, fits: true, isLosslessWebP: true),
    Source(name: "lossless WebP", type: .webP, side: 4096, fits: false, isLosslessWebP: true),
    Source(name: "transparent WebP", type: .webP, side: 4096, fits: false, hasAlpha: true),
    Source(name: "GIF", type: .gif, side: 2896, fits: true),
    Source(name: "GIF", type: .gif, side: 4096, fits: false),
    Source(name: "TIFF", type: .tiff, side: 4096, fits: false),
    Source(name: "overflowing GIF", type: .gif, side: .max, fits: false),
  ]

  @Test(arguments: sources) func theShareMemoryLimitFollowsHowAFormatIsRead(source: Source) {
    #expect(WebImage.fitsInExtension(source.type, source.properties, isLosslessWebP: source.isLosslessWebP) == source.fits)
  }

  nonisolated static let appSources = [
    Source(name: "JPEG", type: .jpeg, side: 8000, fits: true),
    Source(name: "JPEG past the pixel limit", type: .jpeg, side: 8001, fits: false),
    Source(name: "PNG", type: .png, side: 8000, fits: true),
    Source(name: "transparent PNG", type: .png, side: 8000, fits: true, hasAlpha: true),
    Source(name: "indexed PNG", type: .png, side: 7094, fits: true, isIndexed: true),
    Source(name: "indexed PNG", type: .png, side: 7095, fits: false, isIndexed: true),
    Source(name: "interlaced PNG", type: .png, side: 8000, fits: false, interlace: 1),
    Source(name: "tiled HEIC", type: .heic, side: 8000, fits: true, tile: 512),
    Source(name: "one-piece HEIC", type: .heic, side: 8000, fits: false, tile: 8000),
    Source(name: "HEIF, which can hold AV1", type: .heif, side: 8000, fits: false),
    Source(name: "opaque WebP", type: .webP, side: 8000, fits: false),
    Source(name: "lossless WebP", type: .webP, side: 5016, fits: true, isLosslessWebP: true),
    Source(name: "lossless WebP", type: .webP, side: 5017, fits: false, isLosslessWebP: true),
    Source(name: "transparent WebP", type: .webP, side: 5016, fits: true, hasAlpha: true),
    Source(name: "transparent WebP", type: .webP, side: 5017, fits: false, hasAlpha: true),
    Source(name: "GIF", type: .gif, side: 5016, fits: true),
    Source(name: "GIF", type: .gif, side: 5017, fits: false),
  ]

  @Test(arguments: appSources) func theReaderMemoryLimitFollowsHowAFormatIsRead(source: Source) {
    #expect(WebImage.fitsInApp(source.type, source.properties, pixels: source.side * source.side, isLosslessWebP: source.isLosslessWebP) == source.fits)
  }

  @Test func onlyLargeImagesDecodedWholeOrDrawnWaitTheirTurn() {
    let waits = { (source: Source) in WebImage.isDecodedAlone(source.type, source.properties, pixels: source.side * source.side) }
    #expect(waits(Source(name: "GIF", type: .gif, side: 1025, fits: true)))
    #expect(waits(Source(name: "opaque WebP", type: .webP, side: 1025, fits: true)))
    #expect(waits(Source(name: "indexed PNG", type: .png, side: 1025, fits: true, isIndexed: true)))
    #expect(waits(Source(name: "transparent PNG", type: .png, side: 1025, fits: true, hasAlpha: true)))
    #expect(!waits(Source(name: "GIF", type: .gif, side: 1024, fits: true)))
    #expect(!waits(Source(name: "JPEG", type: .jpeg, side: 8000, fits: true)))
    #expect(!waits(Source(name: "PNG", type: .png, side: 8000, fits: true)))
  }

  @Test func aReaderImageThatDecodesPastTheMemoryLimitIsLeftOut() async throws {
    for data in [
      try Self.encodedFlat(8000, 8000, as: .png, indexed: true),
      try Self.encodedFlat(8000, 8000, as: .png, interlaced: true),
      try Self.encodedFlat(8000, 8000, as: .gif),
    ] { #expect(await WebImage.decode(data, shownSide: 120, largestSide: WebImage.largestPictureSide) == nil) }
  }

  @Test func fullSizePhotosStayInReaderWhateverTheirFormat() async throws {
    for data in [
      try Self.encodedFlat(6000, 4000, as: .gif),
      try Self.encodedFlat(6000, 4000, as: .png, indexed: true),
      try Self.encodedFlat(9000, 6000, as: .jpeg),
    ] {
      let image = try await Self.shrunk(data, to: 120)
      #expect(image.width == 120 && image.height == 80)
    }
  }

  static let losslessWebP2048 = "C/J0c7vDwMAQ7uoUEBZg4XMeyNb/f/w/I39BV792w/4Dyf+a2VMumf3zLecqU1/0/+aP8/X/Ps///+e5/f+fQ4F5n5EBAA=="
  static let losslessWebP4096 = "C/J0c9vDxMAQ7uoUEBZg4bMByNb/f/4/M39BV792w/4Dyf+a21VVPD78L6t2Uani5uz4v/ymQueL/ywMrI/e23d1HPjz/f6/z/fr///9PkqMEvQn9tcDAA=="
  static let losslessWebP5017 = "C/J0c2NjYWAId3UKCAuw8PnFzMCgP0P4GQt/QVe/dsP+A8n/mttVVTye/C8vdkk5URd4YRvv4o/P9xTu6Hvxn4WB9dF7+66OE1k7Av88t///83z9v8/z//95vv//v9/vQQREAMoZJUaJUWLwEp95AQ=="
  static let lossyWebP4096 = "7cg/K8QBAMfhn2M4Wa4ki3RKkeQyKBsRpQyXQklkMIguJkQsyCiLhZfgX6EbSElJyp9FZLgMlEEk0ZXueBlXnuX7+fZ0dbS3r24FQW9bS7wn3hhd+vvxZMlGXk0QCSJNE8n74b3t2qpoOLRSVziSeJxMha4Hm4+yP6HWVP9rNH83uV55VlzWOVF/mjMZfzv5OsnGih6Kfg5jY7GP96Od44ucpcvs2uLrYmag9KA0PTVwN/j0ODM0jxBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhBBCCCGEEEIIIYQQQgghhND/o0QQZDLp1EvdWsNV9jzWNdf9XJ14+i7uu93fHO27Wa4vqAi3RBZyaaLp6fLaz9lwEPwC"

  static func riffChunk(_ tag: String, payload: Data) -> Data {
    var chunk = Data(tag.utf8)
    var length = UInt32(payload.count).littleEndian
    chunk.append(Data(bytes: &length, count: 4))
    chunk.append(payload)
    if payload.count & 1 == 1 { chunk.append(0) }
    return chunk
  }

  static func riffWebP(_ chunks: [(String, Data)]) -> Data {
    var body = Data("WEBP".utf8)
    for (tag, payload) in chunks { body.append(riffChunk(tag, payload: payload)) }
    var header = Data("RIFF".utf8)
    var length = UInt32(body.count).littleEndian
    header.append(Data(bytes: &length, count: 4))
    header.append(body)
    return header
  }

  @Test func losslessWebPIsCountedAtEightBytesPerPixel() async throws {
    let small = try Self.fixture(Self.losslessWebP2048)
    let shareBoundary = try Self.fixture(Self.losslessWebP4096)
    let appBoundary = try Self.fixture(Self.losslessWebP5017)
    let lossyBoundary = try Self.fixture(Self.lossyWebP4096)

    for (data, side) in [(small, 2048), (shareBoundary, 4096), (appBoundary, 5017), (lossyBoundary, 4096)] {
      let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
      let properties = try #require(CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])
      #expect(CGImageSourceGetType(source) as String? == UTType.webP.identifier)
      #expect(properties[kCGImagePropertyPixelWidth] as? Int == side)
      #expect(properties[kCGImagePropertyHasAlpha] as? Bool ?? false == false)
    }

    #expect(WebImage.isLosslessWebP(small))
    #expect(WebImage.isLosslessWebP(shareBoundary))
    #expect(WebImage.isLosslessWebP(appBoundary))
    #expect(!WebImage.isLosslessWebP(lossyBoundary))

    let smallShare = try #require(WebImage.extensionThumbnail(small, maxSide: 120))
    #expect(smallShare.width == 120 && smallShare.height == 120)
    let smallApp = try await Self.shrunk(small, to: 120)
    #expect(smallApp.width == 120 && smallApp.height == 120)

    #expect(WebImage.extensionThumbnail(shareBoundary, maxSide: 120) == nil)
    #expect(await WebImage.decode(appBoundary, shownSide: 120, largestSide: WebImage.largestPictureSide) == nil)

    let lossyShare = try #require(WebImage.extensionThumbnail(lossyBoundary, maxSide: 120))
    #expect(lossyShare.width == 120 && lossyShare.height == 120)
  }

  @Test func webPContainerVariantsAndMalformedHeadersAreClassifiedSafely() {
    let extendedLossless = Self.riffWebP([
      ("VP8X", Data(count: 10)),
      ("ICCP", Data([1, 2, 3])),
      ("EXIF", Data([4, 5, 6, 7])),
      ("VP8L", Data([0x2F, 0, 0, 0, 0])),
    ])
    #expect(WebImage.isLosslessWebP(extendedLossless))
    #expect(WebImage.isLosslessWebP((Data([0xAA, 0xBB, 0xCC, 0xDD]) + extendedLossless)[4...]))

    let extendedLossy = Self.riffWebP([
      ("VP8X", Data(count: 10)),
      ("ICCP", Data([1, 2, 3])),
      ("VP8 ", Data([0, 0, 0, 0])),
    ])
    #expect(!WebImage.isLosslessWebP(extendedLossy))
    #expect(!WebImage.isLosslessWebP((Data([0xAA, 0xBB, 0xCC, 0xDD]) + extendedLossy)[4...]))

    let animatedLossless = Self.riffWebP([
      ("VP8X", Data(count: 10)),
      ("ANIM", Data(count: 6)),
      ("ANMF", Data(count: 16) + Self.riffChunk("VP8 ", payload: Data([0, 0, 0, 0]))),
      ("ANMF", Data(count: 16) + Self.riffChunk("VP8L", payload: Data([0x2F, 0, 0, 0, 0]))),
    ])
    #expect(WebImage.isLosslessWebP(animatedLossless))
    #expect(WebImage.isLosslessWebP((Data([0x11, 0x22, 0x33]) + animatedLossless)[3...]))

    let animatedLossy = Self.riffWebP([
      ("VP8X", Data(count: 10)),
      ("ANIM", Data(count: 6)),
      ("ANMF", Data(count: 16) + Self.riffChunk("VP8 ", payload: Data([0, 0, 0, 0]))),
    ])
    #expect(!WebImage.isLosslessWebP(animatedLossy))

    for corrupt in [
      Data(),
      Data("RIFF\u{04}\u{00}\u{00}\u{00}WEBP".utf8),
      Data("NOTR\u{0C}\u{00}\u{00}\u{00}WEBPVP8 \u{00}\u{00}\u{00}\u{00}".utf8),
      Data("RIFF\u{0C}\u{00}\u{00}\u{00}NOPEVP8 \u{00}\u{00}\u{00}\u{00}".utf8),
      Data("RIFF\u{10}\u{00}\u{00}\u{00}WEBPVP8 \u{FF}\u{FF}\u{FF}\u{FF}".utf8),
      Self.riffWebP([("VP8X", Data(count: 10))]),
      Self.riffWebP([("VP8X", Data(count: 10)), ("ANMF", Data(count: 8))]),
    ] {
      #expect(WebImage.isLosslessWebP(corrupt))
    }
  }
}
