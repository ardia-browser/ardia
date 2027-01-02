import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

private actor LargePictures {
  static let shared = LargePictures()

  func shrink(_ data: Data, index: Int, maxSide: Int) -> CGImage? {
    guard !Task.isCancelled,
      let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)
    else { return nil }
    return WebImage.shrink(source, index: index, maxSide: maxSide)
  }
}

nonisolated public enum WebImage {
  public static let largestPictureSide = 16_384
  static let mostPixels = 64_000_000
  static let mostDrawnPixels = 4096 * 4096
  static let mostDrawnPixelsInExtension = 2048 * 2048
  static let mostPixelsDrawnAlongside = 1024 * 1024
  static let mostDecodedBytes = 192 * 1024 * 1024
  static let mostFileBytesInExtension = 4 * 1024 * 1024
  static let mostDecodedBytesInExtension = 64 * 1024 * 1024
  static let largestSideInExtension = 32_768
  static let largestTileSideInExtension = 1024

  @concurrent
  public static func decode(_ data: Data, shownSide: Int, largestSide: Int) async -> CGImage? {
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, options),
      let type = (CGImageSourceGetType(source) as String?).flatMap({ UTType($0) })
    else { return nil }
    let losslessWebP = type == .webP && isLosslessWebP(data)
    let sizes = (0..<min(CGImageSourceGetCount(source), 32)).compactMap { index -> (index: Int, side: Int, isHeavy: Bool)? in
      guard let properties = CGImageSourceCopyPropertiesAtIndex(source, index, options) as? [CFString: Any],
        let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int,
        min(width, height) > 1, max(width, height) <= largestSide,
        fitsInApp(type, properties, pixels: width * height, isLosslessWebP: losslessWebP)
      else { return nil }
      return (index, max(width, height), isDecodedAlone(type, properties, pixels: width * height))
    }
    guard let largest = sizes.max(by: { $0.side < $1.side }) else { return nil }
    if largest.isHeavy { return await LargePictures.shared.shrink(data, index: largest.index, maxSide: shownSide) }
    return shrink(source, index: largest.index, maxSide: shownSide)
  }

  public static func extensionThumbnail(_ data: Data, maxSide: Int) -> CGImage? {
    guard data.count <= mostFileBytesInExtension,
      let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
      let type = (CGImageSourceGetType(source) as String?).flatMap({ UTType($0) }),
      let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      fitsInExtension(type, properties, isLosslessWebP: type == .webP && isLosslessWebP(data))
    else { return nil }
    return shrink(source, index: 0, maxSide: maxSide, mostDrawn: mostDrawnPixelsInExtension)
  }

  public static func extensionThumbnail(_ image: CGImage, maxSide: Int) -> CGImage? {
    let isLight = (image.utType as String?).map { [UTType.png.identifier, UTType.jpeg.identifier].contains($0) } ?? true
    let bytesPerPixel = max(image.bitsPerPixel / 8, isLight ? 4 : 8)
    guard fitsInExtension(width: image.width, height: image.height, bytesPerPixel: bytesPerPixel) else { return nil }
    return drawn(image, orientation: .up, maxSide: maxSide)
  }

  static func fitsInApp(_ type: UTType, _ properties: [CFString: Any], pixels: Int, isLosslessWebP: Bool = false) -> Bool {
    pixels <= mostPixels && (isReadInPieces(type, properties) || pixels * wholeBytesPerPixel(type, properties, isLosslessWebP: isLosslessWebP) <= mostDecodedBytes)
  }

  static func isDecodedAlone(_ type: UTType, _ properties: [CFString: Any], pixels: Int) -> Bool {
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    return pixels > mostPixelsDrawnAlongside && (hasAlpha || !isReadInPieces(type, properties))
  }

  private static func fitsInExtension(width: Int, height: Int, bytesPerPixel: Int) -> Bool {
    guard (1...largestSideInExtension).contains(width), (1...largestSideInExtension).contains(height) else { return false }
    return width * height * bytesPerPixel <= mostDecodedBytesInExtension
  }

  static func fitsInExtension(_ type: UTType, _ properties: [CFString: Any], isLosslessWebP: Bool = false) -> Bool {
    guard let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int else { return false }
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    guard isReadInPieces(type, properties) else {
      return fitsInExtension(width: width, height: height, bytesPerPixel: wholeBytesPerPixel(type, properties, isLosslessWebP: isLosslessWebP))
    }
    return min(width, height) > 0 && max(width, height) <= largestSideInExtension
      && (!hasAlpha || sampling(width: width, height: height, mostDrawn: mostDrawnPixelsInExtension) != nil)
  }

  private static func isReadInPieces(_ type: UTType, _ properties: [CFString: Any]) -> Bool {
    switch type {
    case .jpeg: return true
    case .png:
      let png = properties[kCGImagePropertyPNGDictionary] as? [CFString: Any]
      return properties[kCGImagePropertyIsIndexed] as? Bool != true && properties[kCGImagePropertyDepth] as? Int ?? 0 >= 8
        && png?[kCGImagePropertyPNGInterlaceType] as? Int == 0
    case .heic:
      let tiff = properties[kCGImagePropertyTIFFDictionary] as? [CFString: Any]
      guard let width = tiff?[kCGImagePropertyTIFFTileWidth] as? Int, let height = tiff?[kCGImagePropertyTIFFTileLength] as? Int else { return false }
      return max(width, height) <= largestTileSideInExtension
    default: return false
    }
  }

  private static func wholeBytesPerPixel(_ type: UTType, _ properties: [CFString: Any], isLosslessWebP: Bool = false) -> Int {
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    guard (type == .png || (type == .webP && !isLosslessWebP)), !hasAlpha, properties[kCGImagePropertyDepth] as? Int ?? 16 <= 8 else { return 8 }
    return properties[kCGImagePropertyColorModel] as? String == kCGImagePropertyColorModelGray as String ? 1 : 4
  }

  static func isLosslessWebP(_ data: Data) -> Bool {
    let start = data.startIndex
    let end = data.endIndex
    guard end - start >= 16,
      chunkTag(data, at: start) == 0x5249_4646,
      chunkTag(data, at: start + 8) == 0x5745_4250
    else { return true }
    var at = start + 12
    var sawLossy = false
    while end - at >= 8 {
      let tag = chunkTag(data, at: at)
      let payloadStart = at + 8
      guard let size = Int(exactly: chunkSize(data, at: at + 4)), size <= end - payloadStart else { return true }
      let payloadEnd = payloadStart + size
      switch tag {
      case 0x5650_384C:
        return true
      case 0x5650_3820:
        return false
      case 0x414E_4D46:
        guard payloadEnd - payloadStart >= 16 else { return true }
        switch animatedFrameKind(data, start: payloadStart + 16, end: payloadEnd) {
        case .lossless, .unknown: return true
        case .lossy: sawLossy = true
        }
      default:
        break
      }
      let pad = size & 1
      if pad > end - payloadEnd { break }
      at = payloadEnd + pad
    }
    return !sawLossy
  }

  private enum WebPFrameKind {
    case lossless, lossy, unknown
  }

  private static func animatedFrameKind(_ data: Data, start: Data.Index, end: Data.Index) -> WebPFrameKind {
    var at = start
    while end - at >= 8 {
      let tag = chunkTag(data, at: at)
      let payloadStart = at + 8
      guard let size = Int(exactly: chunkSize(data, at: at + 4)), size <= end - payloadStart else { return .unknown }
      let payloadEnd = payloadStart + size
      switch tag {
      case 0x5650_384C: return .lossless
      case 0x5650_3820: return .lossy
      default: break
      }
      let pad = size & 1
      if pad > end - payloadEnd { break }
      at = payloadEnd + pad
    }
    return .unknown
  }

  private static func chunkTag(_ data: Data, at index: Data.Index) -> UInt32 {
    UInt32(data[index]) << 24 | UInt32(data[index + 1]) << 16 | UInt32(data[index + 2]) << 8 | UInt32(data[index + 3])
  }

  private static func chunkSize(_ data: Data, at index: Data.Index) -> UInt32 {
    UInt32(data[index]) | UInt32(data[index + 1]) << 8 | UInt32(data[index + 2]) << 16 | UInt32(data[index + 3]) << 24
  }

  static func shrink(_ source: CGImageSource, index: Int, maxSide: Int, mostDrawn: Int = mostDrawnPixels) -> CGImage? {
    let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any]
    let width = properties?[kCGImagePropertyPixelWidth] as? Int ?? 0
    let height = properties?[kCGImagePropertyPixelHeight] as? Int ?? 0
    let hasAlpha = properties?[kCGImagePropertyHasAlpha] as? Bool ?? false
    guard hasAlpha, max(width, height) > maxSide, let sampling = sampling(width: width, height: height, mostDrawn: mostDrawn) else {
      return scaledByImageIO(source, index: index, maxSide: maxSide)
    }
    let options = [kCGImageSourceShouldCache: false, kCGImageSourceSubsampleFactor: sampling] as CFDictionary
    let orientation = (properties?[kCGImagePropertyOrientation] as? UInt32).flatMap(CGImagePropertyOrientation.init) ?? .up
    return CGImageSourceCreateImageAtIndex(source, index, options).flatMap { drawn($0, orientation: orientation, maxSide: maxSide) }
  }

  static func sampling(width: Int, height: Int, mostDrawn: Int = mostDrawnPixels) -> Int? {
    [1, 2, 4, 8].first { factor in
      let sides = [width, height].map { (Double($0) / Double(factor)).rounded(.up) }
      return sides[0] * sides[1] <= Double(mostDrawn)
    }
  }

  private static func scaledByImageIO(_ source: CGImageSource, index: Int, maxSide: Int) -> CGImage? {
    let options = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: maxSide,
    ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, index, options)
  }

  private static func drawn(_ image: CGImage, orientation: CGImagePropertyOrientation, maxSide: Int) -> CGImage? {
    let scale = min(Double(maxSide) / Double(max(image.width, image.height)), 1)
    let size = CGSize(width: max((Double(image.width) * scale).rounded(), 1), height: max((Double(image.height) * scale).rounded(), 1))
    let turn = turn(orientation)
    let upright = CGRect(origin: .zero, size: size).applying(turn).size
    let own = image.colorSpace.flatMap { $0.model == .rgb && $0.supportsOutput && !CGColorSpaceUsesExtendedRange($0) ? $0 : nil }
    guard let space = own ?? CGColorSpace(name: CGColorSpace.sRGB),
      let context = CGContext(
        data: nil, width: Int(upright.width), height: Int(upright.height), bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    context.interpolationQuality = .medium
    context.translateBy(x: upright.width / 2, y: upright.height / 2)
    context.concatenate(turn)
    context.draw(image, in: CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height))
    return context.makeImage()
  }

  private static func turn(_ orientation: CGImagePropertyOrientation) -> CGAffineTransform {
    switch orientation {
    case .up: .identity
    case .upMirrored: CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 0, ty: 0)
    case .down: CGAffineTransform(a: -1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
    case .downMirrored: CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
    case .leftMirrored: CGAffineTransform(a: 0, b: -1, c: -1, d: 0, tx: 0, ty: 0)
    case .right: CGAffineTransform(a: 0, b: -1, c: 1, d: 0, tx: 0, ty: 0)
    case .rightMirrored: CGAffineTransform(a: 0, b: 1, c: 1, d: 0, tx: 0, ty: 0)
    case .left: CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: 0, ty: 0)
    }
  }
}
