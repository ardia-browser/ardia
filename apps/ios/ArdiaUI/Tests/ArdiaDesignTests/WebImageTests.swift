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
}
