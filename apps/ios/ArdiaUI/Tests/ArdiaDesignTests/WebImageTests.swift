import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
@testable import ArdiaDesign

@Suite struct WebImageTests {
  static let ink: (r: Int, g: Int, b: Int) = (234, 51, 35)

  static func makeTransparentRedImage(width: Int, height: Int) throws -> CGImage {
    let colorSpace = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    let context = try #require(CGContext(
      data: nil,
      width: width,
      height: height,
      bitsPerComponent: 8,
      bytesPerRow: 0,
      space: colorSpace,
      bitmapInfo: bitmapInfo
    ))
    context.clear(CGRect(x: 0, y: 0, width: width, height: height))
    context.setShouldAntialias(true)
    context.setFillColor(red: CGFloat(ink.r) / 255, green: CGFloat(ink.g) / 255, blue: CGFloat(ink.b) / 255, alpha: 1)
    let insetX = CGFloat(width) / 6
    let insetY = CGFloat(height) / 6
    context.fillEllipse(in: CGRect(x: insetX, y: insetY, width: CGFloat(width) - insetX * 2, height: CGFloat(height) - insetY * 2))
    return try #require(context.makeImage())
  }

  static func makeOpaqueRedImage(width: Int, height: Int) throws -> CGImage {
    let colorSpace = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let bitmapInfo = CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    let context = try #require(CGContext(
      data: nil,
      width: width,
      height: height,
      bitsPerComponent: 8,
      bytesPerRow: 0,
      space: colorSpace,
      bitmapInfo: bitmapInfo
    ))
    context.setFillColor(red: CGFloat(ink.r) / 255, green: CGFloat(ink.g) / 255, blue: CGFloat(ink.b) / 255, alpha: 1)
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    return try #require(context.makeImage())
  }

  static func encodePNG(_ image: CGImage, orientation: Int? = nil) throws -> Data {
    let data = NSMutableData()
    let destination = try #require(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
    let properties = orientation.map { [kCGImagePropertyOrientation: $0] as CFDictionary }
    CGImageDestinationAddImage(destination, image, properties)
    #expect(CGImageDestinationFinalize(destination))
    return data as Data
  }

  static func encodeMultiFrameTIFF(_ images: [CGImage]) throws -> Data {
    let data = NSMutableData()
    let destination = try #require(CGImageDestinationCreateWithData(data, UTType.tiff.identifier as CFString, images.count, nil))
    for image in images {
      CGImageDestinationAddImage(destination, image, nil)
    }
    #expect(CGImageDestinationFinalize(destination))
    return data as Data
  }

  static func unpremultipliedPixels(of image: CGImage) throws -> [(r: Int, g: Int, b: Int, a: Int)] {
    let width = image.width
    let height = image.height
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    let colorSpace = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    let context = try #require(CGContext(
      data: &bytes,
      width: width,
      height: height,
      bitsPerComponent: 8,
      bytesPerRow: width * 4,
      space: colorSpace,
      bitmapInfo: bitmapInfo
    ))
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    var pixels: [(r: Int, g: Int, b: Int, a: Int)] = []
    pixels.reserveCapacity(width * height)
    for offset in stride(from: 0, to: bytes.count, by: 4) {
      let a = Int(bytes[offset + 3])
      if a == 0 {
        pixels.append((0, 0, 0, 0))
      } else if a == 255 {
        pixels.append((Int(bytes[offset]), Int(bytes[offset + 1]), Int(bytes[offset + 2]), 255))
      } else {
        let r = min((Int(bytes[offset]) * 255 + a / 2) / a, 255)
        let g = min((Int(bytes[offset + 1]) * 255 + a / 2) / a, 255)
        let b = min((Int(bytes[offset + 2]) * 255 + a / 2) / a, 255)
        pixels.append((r, g, b, a))
      }
    }
    return pixels
  }

  static func assertCleanRedSoftEdges(_ image: CGImage, context: String) throws {
    let pixels = try unpremultipliedPixels(of: image)
    var softCount = 0
    var minSoftRed = 255
    for pixel in pixels where pixel.a >= 16 && pixel.a < 255 {
      softCount += 1
      minSoftRed = min(minSoftRed, pixel.r)
      #expect(
        abs(pixel.r - ink.r) <= 16 && abs(pixel.g - ink.g) <= 16 && abs(pixel.b - ink.b) <= 16,
        "\(context): darkened soft edge pixel \(pixel) (minSoftRed=\(minSoftRed))"
      )
    }
    #expect(softCount > 0, "\(context): expected soft-edge pixels")
  }

  @Test func transparentRedSoftEdgesStayBrightWhenShrunk() async throws {
    for side in [72, 96, 128, 180, 192, 256] {
      for target in [32, 64] {
        let png = try Self.encodePNG(try Self.makeTransparentRedImage(width: side, height: side))
        let decoded = try #require(await WebImage.decode(png, shownSide: target, largestSide: 1024))
        #expect(decoded.width == target)
        #expect(decoded.height == target)
        try Self.assertCleanRedSoftEdges(decoded, context: "\(side) to \(target)")
      }
    }
  }

  @Test func opaqueImageShrinksCleanly() async throws {
    let png = try Self.encodePNG(try Self.makeOpaqueRedImage(width: 192, height: 192))
    let decoded = try #require(await WebImage.decode(png, shownSide: 64, largestSide: 1024))
    #expect(decoded.width == 64)
    #expect(decoded.height == 64)
    let pixels = try Self.unpremultipliedPixels(of: decoded)
    let center = pixels[32 * 64 + 32]
    #expect(center.a == 255)
    #expect(abs(center.r - Self.ink.r) <= 4)
    #expect(abs(center.g - Self.ink.g) <= 4)
    #expect(abs(center.b - Self.ink.b) <= 4)
  }

  @Test func alreadySmallTransparentImageKeepsSizeAndCleanEdges() async throws {
    let png = try Self.encodePNG(try Self.makeTransparentRedImage(width: 48, height: 48))
    let decoded = try #require(await WebImage.decode(png, shownSide: 64, largestSide: 1024))
    #expect(decoded.width == 48)
    #expect(decoded.height == 48)
    try Self.assertCleanRedSoftEdges(decoded, context: "48 to 64")
  }

  @Test func nonSquareTransparentImagePreservesAspectRatio() async throws {
    let png = try Self.encodePNG(try Self.makeTransparentRedImage(width: 192, height: 96))
    let decoded = try #require(await WebImage.decode(png, shownSide: 64, largestSide: 1024))
    #expect(decoded.width == 64)
    #expect(decoded.height == 32)
    try Self.assertCleanRedSoftEdges(decoded, context: "192x96 to 64")
  }

  @Test func rotatedTransparentImageDecodesUprightWithCleanEdges() async throws {
    let png = try Self.encodePNG(try Self.makeTransparentRedImage(width: 192, height: 96), orientation: 6)
    let decoded = try #require(await WebImage.decode(png, shownSide: 64, largestSide: 1024))
    #expect(decoded.width == 32)
    #expect(decoded.height == 64)
    try Self.assertCleanRedSoftEdges(decoded, context: "192x96 orientation 6 to 64")
  }

  @Test func multiFrameImagePicksLargestValidFrame() async throws {
    let small = try Self.makeTransparentRedImage(width: 32, height: 32)
    let large = try Self.makeTransparentRedImage(width: 192, height: 192)
    let tiff = try Self.encodeMultiFrameTIFF([small, large])
    let decoded = try #require(await WebImage.decode(tiff, shownSide: 64, largestSide: 1024))
    #expect(decoded.width == 64)
    #expect(decoded.height == 64)
    try Self.assertCleanRedSoftEdges(decoded, context: "multi-frame tiff")
  }

  @Test func nonPositiveShownSideReturnsNil() async throws {
    let png = try Self.encodePNG(try Self.makeTransparentRedImage(width: 192, height: 192))
    #expect(await WebImage.decode(png, shownSide: 0, largestSide: 1024) == nil)
    #expect(await WebImage.decode(png, shownSide: -1, largestSide: 1024) == nil)
  }
}
