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
  public static let mostDrawnPixels = 4096 * 4096
  public static let mostDrawnPixelsInExtension = 2048 * 2048
  static let mostPixelsDrawnAlongside = 1024 * 1024

  @concurrent
  public static func decode(_ data: Data, shownSide: Int, largestSide: Int) async -> CGImage? {
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, options) else { return nil }
    let sizes = (0..<min(CGImageSourceGetCount(source), 32)).compactMap { index -> (index: Int, side: Int, isHeavy: Bool)? in
      guard let properties = CGImageSourceCopyPropertiesAtIndex(source, index, options) as? [CFString: Any],
        let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int,
        min(width, height) > 1, max(width, height) <= largestSide, width * height <= mostPixels
      else { return nil }
      let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
      return (index, max(width, height), hasAlpha && width * height > mostPixelsDrawnAlongside)
    }
    guard let largest = sizes.max(by: { $0.side < $1.side }) else { return nil }
    if largest.isHeavy { return await LargePictures.shared.shrink(data, index: largest.index, maxSide: shownSide) }
    return shrink(source, index: largest.index, maxSide: shownSide)
  }

  public static func extensionThumbnail(_ data: Data, maxSide: Int) -> CGImage? {
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard maxSide > 0,
      let source = CGImageSourceCreateWithData(data as CFData, options),
      let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, options) as? [CFString: Any],
      let width = properties[kCGImagePropertyPixelWidth] as? Int,
      let height = properties[kCGImagePropertyPixelHeight] as? Int,
      min(width, height) > 1, max(width, height) <= largestPictureSide
    else { return nil }
    let pixelLimit = canStreamShrink(source: source, properties: properties, data: data) ? mostPixels : mostDrawnPixelsInExtension
    guard width <= pixelLimit / height else { return nil }
    return shrink(source, index: 0, maxSide: maxSide, mostDrawn: mostDrawnPixelsInExtension)
  }

  public static func shrink(_ source: CGImageSource, index: Int, maxSide: Int, mostDrawn: Int = mostDrawnPixels) -> CGImage? {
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

  private static func canStreamShrink(source: CGImageSource, properties: [CFString: Any], data: Data) -> Bool {
    guard let type = CGImageSourceGetType(source) as String? else { return false }
    if type == UTType.jpeg.identifier || type == UTType.heic.identifier || type == UTType.heif.identifier {
      return true
    }
    guard type == UTType.png.identifier else { return false }
    if properties[kCGImagePropertyIsIndexed] as? Bool == true { return false }
    let png = properties[kCGImagePropertyPNGDictionary] as? [CFString: Any]
    if (png?[kCGImagePropertyPNGInterlaceType] as? Int ?? 0) != 0 { return false }
    return !pngHeaderNeedsWholeDecode(data)
  }

  private static func pngHeaderNeedsWholeDecode(_ data: Data) -> Bool {
    let prefix: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
    guard data.count >= 29, data.starts(with: prefix) else { return true }
    let base = data.startIndex
    guard data[base + 12] == 0x49, data[base + 13] == 0x48, data[base + 14] == 0x44, data[base + 15] == 0x52 else { return true }
    return data[base + 25] == 3 || data[base + 28] != 0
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
    let own = image.colorSpace.flatMap { $0.model == .rgb && $0.supportsOutput ? $0 : nil }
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
