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
  static let mostDecodedBytesInApp = 128 * 1024 * 1024
  static let mostFileBytesInExtension = 4 * 1024 * 1024
  static let mostDecodedBytesInExtension = 64 * 1024 * 1024
  static let largestSideInExtension = 32_768
  static let largestTileSideInExtension = 1024

  @concurrent
  public static func decode(_ data: Data, shownSide: Int, largestSide: Int) async -> CGImage? {
    guard shownSide > 0, largestSide > 0 else { return nil }
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, options) else { return nil }
    let type = (CGImageSourceGetType(source) as String?).flatMap({ UTType($0) })
    let indexedPNG = type == .png && isIndexedPNG(data)
    let sizes = (0..<min(CGImageSourceGetCount(source), 32)).compactMap { index -> (index: Int, side: Int, isHeavy: Bool)? in
      guard let properties = CGImageSourceCopyPropertiesAtIndex(source, index, options) as? [CFString: Any],
        fitsInApp(type, properties, largestSide: largestSide, indexedPNG: indexedPNG),
        let width = properties[kCGImagePropertyPixelWidth] as? Int,
        let height = properties[kCGImagePropertyPixelHeight] as? Int
      else { return nil }
      return (index, max(width, height), needsSerialDecode(type, properties, indexedPNG: indexedPNG))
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
      fitsInExtension(type, properties, indexedPNG: type == .png && isIndexedPNG(data))
    else { return nil }
    return shrink(source, index: 0, maxSide: maxSide, mostDrawn: mostDrawnPixelsInExtension)
  }

  public static func extensionThumbnail(_ image: CGImage, maxSide: Int) -> CGImage? {
    let isLight = (image.utType as String?).map { [UTType.png.identifier, UTType.jpeg.identifier].contains($0) } ?? true
    let bytesPerPixel = max(image.bitsPerPixel / 8, isLight ? 4 : 8)
    guard fitsInExtension(width: image.width, height: image.height, bytesPerPixel: bytesPerPixel) else { return nil }
    return drawn(image, orientation: .up, maxSide: maxSide)
  }

  private static func fitsWhole(width: Int, height: Int, bytesPerPixel: Int, maxSide: Int, byteLimit: Int) -> Bool {
    guard width > 0, height > 0, max(width, height) <= maxSide, bytesPerPixel > 0 else { return false }
    return width <= byteLimit / bytesPerPixel / height
  }

  private static func fitsInExtension(width: Int, height: Int, bytesPerPixel: Int) -> Bool {
    fitsWhole(
      width: width, height: height, bytesPerPixel: bytesPerPixel,
      maxSide: largestSideInExtension, byteLimit: mostDecodedBytesInExtension)
  }

  static func fitsInApp(_ type: UTType?, _ properties: [CFString: Any], largestSide: Int = largestPictureSide, indexedPNG: Bool = false) -> Bool {
    guard largestSide > 0,
      let width = properties[kCGImagePropertyPixelWidth] as? Int,
      let height = properties[kCGImagePropertyPixelHeight] as? Int,
      min(width, height) > 1, max(width, height) <= largestSide, width <= mostPixels / height
    else { return false }
    guard !isReadInPieces(type, properties, indexedPNG: indexedPNG) else { return true }
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    return fitsWhole(
      width: width, height: height, bytesPerPixel: wholeBytesPerPixel(type, properties, hasAlpha: hasAlpha),
      maxSide: largestSide, byteLimit: mostDecodedBytesInApp)
  }

  static func needsSerialDecode(_ type: UTType?, _ properties: [CFString: Any], indexedPNG: Bool = false) -> Bool {
    guard let width = properties[kCGImagePropertyPixelWidth] as? Int,
      let height = properties[kCGImagePropertyPixelHeight] as? Int,
      width > 0, height > 0
    else { return false }
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    return (hasAlpha || !isReadInPieces(type, properties, indexedPNG: indexedPNG)) && width > mostPixelsDrawnAlongside / height
  }

  static func fitsInExtension(_ type: UTType, _ properties: [CFString: Any], indexedPNG: Bool = false) -> Bool {
    guard let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int else { return false }
    let hasAlpha = properties[kCGImagePropertyHasAlpha] as? Bool ?? false
    guard isReadInPieces(type, properties, indexedPNG: indexedPNG) else {
      return fitsInExtension(width: width, height: height, bytesPerPixel: wholeBytesPerPixel(type, properties, hasAlpha: hasAlpha))
    }
    return min(width, height) > 0 && max(width, height) <= largestSideInExtension
      && (!hasAlpha || sampling(width: width, height: height, mostDrawn: mostDrawnPixelsInExtension) != nil)
  }

  private static func isReadInPieces(_ type: UTType?, _ properties: [CFString: Any], indexedPNG: Bool = false) -> Bool {
    guard let type else { return false }
    switch type {
    case .jpeg: return true
    case .png:
      let png = properties[kCGImagePropertyPNGDictionary] as? [CFString: Any]
      return !indexedPNG && properties[kCGImagePropertyIsIndexed] as? Bool != true
        && properties[kCGImagePropertyDepth] as? Int ?? 0 >= 8
        && png?[kCGImagePropertyPNGInterlaceType] as? Int == 0
    case .heic:
      let tiff = properties[kCGImagePropertyTIFFDictionary] as? [CFString: Any]
      guard let width = tiff?[kCGImagePropertyTIFFTileWidth] as? Int, let height = tiff?[kCGImagePropertyTIFFTileLength] as? Int else { return false }
      return max(width, height) <= largestTileSideInExtension
    default: return false
    }
  }

  private static func wholeBytesPerPixel(_ type: UTType?, _ properties: [CFString: Any], hasAlpha: Bool) -> Int {
    guard let type, type == .png || type == .webP, !hasAlpha, properties[kCGImagePropertyDepth] as? Int ?? 16 <= 8 else { return 8 }
    return properties[kCGImagePropertyColorModel] as? String == kCGImagePropertyColorModelGray as String ? 1 : 4
  }

  private static func isIndexedPNG(_ data: Data) -> Bool {
    guard data.count > 25, data.starts(with: [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      data.dropFirst(12).starts(with: [0x49, 0x48, 0x44, 0x52])
    else { return false }
    return data[data.index(data.startIndex, offsetBy: 25)] == 3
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
