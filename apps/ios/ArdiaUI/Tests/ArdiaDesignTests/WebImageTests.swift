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

  nonisolated static func webP(_ chunks: [(name: String, body: Data)]) -> Data {
    let bytes = { (count: Int) in withUnsafeBytes(of: UInt32(count).littleEndian) { Data($0) } }
    let body = chunks.reduce(Data("WEBP".utf8)) { $0 + Data($1.name.utf8) + bytes($1.body.count) + $1.body + Data(count: $1.body.count % 2) }
    return Data("RIFF".utf8) + bytes(body.count) + body
  }

  static func losslessWebP(_ side: Int, isAnimated: Bool = false) throws -> Data {
    let sides = UInt32(side - 1) | UInt32(side - 1) << 14
    let flat = try #require(Data(base64Encoded: "B9CZqnek/4GI6H8A"))
    let picture = Data([0x2F]) + withUnsafeBytes(of: sides.littleEndian) { Data($0) } + flat
    let padding = (name: "JUNK", body: Data(count: 4096))
    guard isAnimated else { return webP([("VP8L", picture), padding]) }
    let canvas = (0..<2).reduce(Data()) { all, _ in all + withUnsafeBytes(of: UInt32(side - 1).littleEndian) { Data($0.prefix(3)) } }
    let frame = Data(count: 6) + canvas + Data([100, 0, 0, 0]) + webP([("VP8L", picture)]).dropFirst(12)
    return webP([("VP8X", Data([2, 0, 0, 0]) + canvas), ("ANIM", Data(count: 6)), ("ANMF", frame), ("ANMF", frame), padding])
  }

  static let lossyWebP = "7ck/K4QBHMDxn+mxXK6sejpuUF6AzsBAnrpFl8FZlUVhkDJcyiabshAG5RVQRuN1lEsmcuVPVmwMysN7uPXznb71ma1m2d16RH16sjZXq5Sa/397XTjuGYliFCdWRg+qp+Whk1JvbBV2llZfNhbSTvIc0X+fXD6M9W2eraU/i2/jX1etxvve7vfj8ODnxczU0/LRNsYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhjjrng+4jc/rOf5azsrn9/keWegUUnbycd+SJLUfX8="

  static func animatedPNG(_ side: Int) throws -> Data {
    let data = NSMutableData()
    let destination = try #require(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 2, nil))
    let delay = [kCGImagePropertyPNGDictionary: [kCGImagePropertyAPNGDelayTime: 0.1]] as CFDictionary
    for _ in 0..<2 { CGImageDestinationAddImage(destination, try flat(side, side, indexed: false), delay) }
    #expect(CGImageDestinationFinalize(destination))
    return data as Data
  }

  static func readableSide(_ data: Data) throws -> Int? {
    let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
    return (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])?[kCGImagePropertyPixelWidth] as? Int
  }

  @Test func losslessAndAnimatedFilesAreCountedAtTheirFullSizeInTheShareExtension() throws {
    for (most, file) in [
      (2896, { try Self.losslessWebP($0) }), (2048, { try Self.losslessWebP($0, isAnimated: true) }), (2896, Self.animatedPNG),
    ] as [(Int, (Int) throws -> Data)] {
      let (kept, refused) = (try file(most), try file(most + 1))
      #expect(WebImage.extensionThumbnail(kept, maxSide: 120)?.width == 120)
      #expect(try Self.readableSide(refused) == most + 1)
      #expect(WebImage.extensionThumbnail(refused, maxSide: 120) == nil)
    }
    #expect(WebImage.extensionThumbnail(try Self.fixture(Self.lossyWebP), maxSide: 120)?.width == 120)
  }

  @Test func losslessAndAnimatedFilesAreCountedAtTheirFullSizeInReader() async throws {
    for (side, file) in [
      (5017, try Self.losslessWebP(5017)), (3548, try Self.losslessWebP(3548, isAnimated: true)), (5017, try Self.animatedPNG(5017)),
    ] {
      #expect(try Self.readableSide(file) == side)
      #expect(await WebImage.decode(file, shownSide: 120, largestSide: WebImage.largestPictureSide) == nil)
    }
    #expect(try await Self.shrunk(Self.losslessWebP(4096), to: 120).width == 120)
  }

  @Test func onlyAFileWhoseFirstPictureIsLossyCountsAsLossy() {
    let file = { (names: [String]) in Self.webP(names.map { ($0, Data(count: 3)) }) }
    #expect(WebImage.isLossyWebP(file(["VP8 "])))
    #expect(WebImage.isLossyWebP(file(["VP8X", "ICCP", "VP8 ", "VP8L"])))
    #expect(!WebImage.isLossyWebP(file(["JUNK", "VP8L", "VP8 "])))
    #expect(!WebImage.isLossyWebP(file(["VP8X", "ANMF"])))
    #expect(WebImage.isLossyWebP((Data(count: 5) + file(["JUNK", "VP8 "])).dropFirst(5)))
    let whole = file(["VP8X", "VP8 "])
    for count in 0..<32 { #expect(!WebImage.isLossyWebP(whole.prefix(count))) }
    let endless = Data("RIFF0000WEBPJUNK".utf8) + Data(repeating: 0xFF, count: 4) + Data("VP8 0000".utf8)
    #expect(!WebImage.isLossyWebP(endless))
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
    var isAnimated = false
    var chunks = ["VP8 "]

    var testDescription: String { "\(name), \(side) px" }
    var file: Data { WebImageTests.webP(chunks.map { ($0, Data()) }) }
    var properties: [CFString: Any] {
      var all: [CFString: Any] = [
        kCGImagePropertyPixelWidth: side, kCGImagePropertyPixelHeight: side, kCGImagePropertyDepth: depth, kCGImagePropertyHasAlpha: hasAlpha,
        kCGImagePropertyIsIndexed: isIndexed,
        kCGImagePropertyPNGDictionary: [kCGImagePropertyPNGInterlaceType: interlace].merging(isAnimated ? [kCGImagePropertyAPNGDelayTime: 0] : [:]) { $1 },
        kCGImagePropertyColorModel: isGray ? kCGImagePropertyColorModelGray : kCGImagePropertyColorModelRGB,
      ]
      if isAnimated, type == .webP { all[kCGImagePropertyWebPDictionary] = [kCGImagePropertyWebPDelayTime: 0.1] }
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
    Source(name: "animated PNG", type: .png, side: 2896, fits: true, isAnimated: true),
    Source(name: "animated PNG", type: .png, side: 2897, fits: false, isAnimated: true),
    Source(name: "lossy WebP", type: .webP, side: 4096, fits: true),
    Source(name: "lossy WebP with a color profile", type: .webP, side: 4096, fits: true, chunks: ["VP8X", "ICCP", "VP8 "]),
    Source(name: "lossless WebP", type: .webP, side: 2896, fits: true, chunks: ["VP8L"]),
    Source(name: "lossless WebP", type: .webP, side: 2897, fits: false, chunks: ["VP8L"]),
    Source(name: "lossless WebP with a color profile", type: .webP, side: 2897, fits: false, chunks: ["VP8X", "ICCP", "VP8L"]),
    Source(name: "WebP of an unknown kind", type: .webP, side: 2897, fits: false, chunks: ["VP8X"]),
    Source(name: "animated WebP", type: .webP, side: 2048, fits: true, isAnimated: true),
    Source(name: "animated WebP", type: .webP, side: 2049, fits: false, isAnimated: true),
    Source(name: "transparent WebP", type: .webP, side: 4096, fits: false, hasAlpha: true),
    Source(name: "GIF", type: .gif, side: 2896, fits: true),
    Source(name: "GIF", type: .gif, side: 4096, fits: false),
    Source(name: "TIFF", type: .tiff, side: 4096, fits: false),
    Source(name: "overflowing GIF", type: .gif, side: .max, fits: false),
  ]

  @Test(arguments: sources) func theShareMemoryLimitFollowsHowAFormatIsRead(source: Source) {
    #expect(WebImage.fitsInExtension(source.file, source.type, source.properties) == source.fits)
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
    Source(name: "animated PNG", type: .png, side: 5016, fits: true, isAnimated: true),
    Source(name: "animated PNG", type: .png, side: 5017, fits: false, isAnimated: true),
    Source(name: "lossy WebP", type: .webP, side: 7094, fits: true),
    Source(name: "lossy WebP", type: .webP, side: 7095, fits: false),
    Source(name: "lossless WebP", type: .webP, side: 5016, fits: true, chunks: ["VP8L"]),
    Source(name: "lossless WebP", type: .webP, side: 5017, fits: false, chunks: ["VP8L"]),
    Source(name: "animated WebP", type: .webP, side: 3547, fits: true, isAnimated: true),
    Source(name: "animated WebP", type: .webP, side: 3548, fits: false, isAnimated: true),
    Source(name: "transparent WebP", type: .webP, side: 5016, fits: true, hasAlpha: true),
    Source(name: "transparent WebP", type: .webP, side: 5017, fits: false, hasAlpha: true),
    Source(name: "GIF", type: .gif, side: 5016, fits: true),
    Source(name: "GIF", type: .gif, side: 5017, fits: false),
  ]

  @Test(arguments: appSources) func theReaderMemoryLimitFollowsHowAFormatIsRead(source: Source) {
    #expect(WebImage.fitsInApp(source.file, source.type, source.properties, pixels: source.side * source.side) == source.fits)
  }

  @Test func onlyLargeImagesDecodedWholeOrDrawnWaitTheirTurn() {
    let waits = { (source: Source) in WebImage.isDecodedAlone(source.type, source.properties, pixels: source.side * source.side) }
    #expect(waits(Source(name: "GIF", type: .gif, side: 1025, fits: true)))
    #expect(waits(Source(name: "lossy WebP", type: .webP, side: 1025, fits: true)))
    #expect(waits(Source(name: "animated PNG", type: .png, side: 1025, fits: true, isAnimated: true)))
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
}
