import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
import zlib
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

  static func pngChunk(_ type: [UInt8], _ payload: Data) -> Data {
    var body = Data(type)
    body.append(payload)
    let crc = body.withUnsafeBytes { ptr -> UInt32 in
      UInt32(zlib.crc32(0, ptr.bindMemory(to: Bytef.self).baseAddress, uInt(ptr.count)))
    }
    var out = Data()
    var length = UInt32(payload.count).bigEndian
    withUnsafeBytes(of: &length) { out.append(contentsOf: $0) }
    out.append(body)
    var crcBE = crc.bigEndian
    withUnsafeBytes(of: &crcBE) { out.append(contentsOf: $0) }
    return out
  }

  static func deflateRows(_ feed: ((UnsafePointer<UInt8>, Int) -> Void) -> Void) -> Data {
    var stream = z_stream()
    deflateInit_(&stream, Z_DEFAULT_COMPRESSION, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size))
    defer { deflateEnd(&stream) }
    var output = Data()
    var buffer = [UInt8](repeating: 0, count: 65_536)
    feed { ptr, count in
      stream.next_in = UnsafeMutablePointer(mutating: ptr)
      stream.avail_in = uInt(count)
      while stream.avail_in > 0 {
        buffer.withUnsafeMutableBufferPointer { outBuf in
          stream.next_out = outBuf.baseAddress
          stream.avail_out = uInt(outBuf.count)
          deflate(&stream, Z_NO_FLUSH)
          let produced = outBuf.count - Int(stream.avail_out)
          if produced > 0 { output.append(outBuf.baseAddress!, count: produced) }
        }
      }
    }
    while true {
      var status: Int32 = Z_OK
      buffer.withUnsafeMutableBufferPointer { outBuf in
        stream.next_out = outBuf.baseAddress
        stream.avail_out = uInt(outBuf.count)
        status = deflate(&stream, Z_FINISH)
        let produced = outBuf.count - Int(stream.avail_out)
        if produced > 0 { output.append(outBuf.baseAddress!, count: produced) }
      }
      if status == Z_STREAM_END { break }
    }
    return output
  }

  static func indexedPNG(width: Int, height: Int, withAlpha: Bool, drawCircle: Bool = false) -> Data {
    var ihdr = Data()
    var w = UInt32(width).bigEndian
    var h = UInt32(height).bigEndian
    withUnsafeBytes(of: &w) { ihdr.append(contentsOf: $0) }
    withUnsafeBytes(of: &h) { ihdr.append(contentsOf: $0) }
    ihdr.append(contentsOf: [8, 3, 0, 0, 0])
    let plte = Data([0, 0, 0, UInt8(ink.red), UInt8(ink.green), UInt8(ink.blue)])
    let idat = deflateRows { write in
      var row = [UInt8](repeating: 0, count: width + 1)
      if drawCircle {
        let cx = Double(width) / 2
        let cy = Double(height) / 2
        let r2 = pow(Double(min(width, height)) / 3, 2)
        for y in 0..<height {
          row[0] = 0
          let dy = Double(y) - cy
          for x in 0..<width {
            let dx = Double(x) - cx
            row[x + 1] = (dx * dx + dy * dy <= r2) ? 1 : 0
          }
          row.withUnsafeBufferPointer { write($0.baseAddress!, $0.count) }
        }
      } else {
        row.withUnsafeBufferPointer { ptr in
          for _ in 0..<height { write(ptr.baseAddress!, ptr.count) }
        }
      }
    }
    var out = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
    out.append(pngChunk([0x49, 0x48, 0x44, 0x52], ihdr))
    out.append(pngChunk([0x50, 0x4C, 0x54, 0x45], plte))
    if withAlpha { out.append(pngChunk([0x74, 0x52, 0x4E, 0x53], Data([0, 255]))) }
    out.append(pngChunk([0x49, 0x44, 0x41, 0x54], idat))
    out.append(pngChunk([0x49, 0x45, 0x4E, 0x44], Data()))
    return out
  }

  static func rgbaPNG(width: Int, height: Int, interlaced: Bool) -> Data {
    var ihdr = Data()
    var w = UInt32(width).bigEndian
    var h = UInt32(height).bigEndian
    withUnsafeBytes(of: &w) { ihdr.append(contentsOf: $0) }
    withUnsafeBytes(of: &h) { ihdr.append(contentsOf: $0) }
    ihdr.append(contentsOf: [8, 6, 0, 0, interlaced ? 1 : 0])
    let idat = deflateRows { write in
      let passes = interlaced
        ? [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
        : [(0, 0, 1, 1)]
      for (x0, y0, dx, dy) in passes {
        let pw = width > x0 ? (width - x0 + dx - 1) / dx : 0
        let ph = height > y0 ? (height - y0 + dy - 1) / dy : 0
        guard pw > 0, ph > 0 else { continue }
        var row = [UInt8](repeating: 0, count: 1 + pw * 4)
        for i in 0..<pw {
          let o = 1 + i * 4
          row[o] = UInt8(ink.red)
          row[o + 1] = UInt8(ink.green)
          row[o + 2] = UInt8(ink.blue)
          row[o + 3] = 255
        }
        row.withUnsafeBufferPointer { ptr in
          for _ in 0..<ph { write(ptr.baseAddress!, ptr.count) }
        }
      }
    }
    var out = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
    out.append(pngChunk([0x49, 0x48, 0x44, 0x52], ihdr))
    out.append(pngChunk([0x49, 0x44, 0x41, 0x54], idat))
    out.append(pngChunk([0x49, 0x45, 0x4E, 0x44], Data()))
    return out
  }

  @Test func theLargestFrameIsShown() async throws {
    let image = try await Self.shrunk(Self.encoded([Self.icon(32, 32), Self.icon(192, 192)], as: .tiff), to: 64)
    #expect(image.width == 64)
    #expect(try Self.darkened(image) == 0)
  }

  @Test func extensionPreviewRejectsHugeIndexedPNGWithAlpha() {
    let data = Self.indexedPNG(width: 8000, height: 8000, withAlpha: true)
    #expect(data.count < 100 * 1024)
    #expect(WebImage.extensionThumbnail(data, maxSide: 120) == nil)
  }

  @Test func extensionPreviewRejectsHugeOpaqueIndexedPNG() {
    let data = Self.indexedPNG(width: 8000, height: 8000, withAlpha: false)
    #expect(data.count < 100 * 1024)
    #expect(WebImage.extensionThumbnail(data, maxSide: 120) == nil)
  }

  @Test func extensionPreviewRejectsHugeWholeDecodedFormats() throws {
    let interlaced = Self.rgbaPNG(width: 8000, height: 8000, interlaced: true)
    #expect(WebImage.extensionThumbnail(interlaced, maxSide: 120) == nil)
    let tiff = try Self.encoded([Self.icon(4096, 4096, alpha: .noneSkipLast)], as: .tiff)
    #expect(WebImage.extensionThumbnail(tiff, maxSide: 120) == nil)
  }

  @Test func extensionPreviewAllowsNormalIndexedPNGWithCleanAlphaEdges() throws {
    let data = Self.indexedPNG(width: 512, height: 512, withAlpha: true, drawCircle: true)
    let image = try #require(WebImage.extensionThumbnail(data, maxSide: 120))
    #expect(image.width == 120 && image.height == 120)
    #expect(try Self.darkened(image) == 0)
  }

  @Test func extensionPreviewAllowsLargeJPEGAndLongScreenshotPNG() throws {
    let jpeg = try Self.encoded([Self.icon(6000, 4000, alpha: .noneSkipLast)], as: .jpeg)
    let photo = try #require(WebImage.extensionThumbnail(jpeg, maxSide: 120))
    #expect(photo.width == 120 && photo.height == 80)

    let screenshotData = Self.rgbaPNG(width: 1290, height: 12_000, interlaced: false)
    let screenshot = try #require(WebImage.extensionThumbnail(screenshotData, maxSide: 120))
    #expect(max(screenshot.width, screenshot.height) <= 120)
    #expect(screenshot.height == 120 && screenshot.width >= 12)
  }
}
