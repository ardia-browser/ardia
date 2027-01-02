import CoreGraphics
import Foundation
import ImageIO

nonisolated public enum WebImage {
  public static let largestPictureSide = 16_384
  static let mostPixels = 64_000_000
  static let uprightOrientation = 1

  @concurrent
  public static func decode(_ data: Data, shownSide: Int, largestSide: Int) async -> CGImage? {
    thumbnail(data, shownSide: shownSide, largestSide: largestSide)
  }

  public static func thumbnail(_ data: Data, shownSide: Int, largestSide: Int) -> CGImage? {
    guard shownSide > 0, largestSide > 0 else { return nil }
    let options = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithData(data as CFData, options) else { return nil }
    let frames = (0..<min(CGImageSourceGetCount(source), 32)).compactMap {
      index -> (index: Int, side: Int, hasAlpha: Bool, orientation: Int)? in
      guard let properties = CGImageSourceCopyPropertiesAtIndex(source, index, options) as? [CFString: Any],
        let width = properties[kCGImagePropertyPixelWidth] as? Int,
        let height = properties[kCGImagePropertyPixelHeight] as? Int,
        min(width, height) > 1,
        max(width, height) <= largestSide,
        width <= mostPixels / height
      else { return nil }
      let hasAlpha = (properties[kCGImagePropertyHasAlpha] as? Bool) == true
      let orientation = (properties[kCGImagePropertyOrientation] as? Int) ?? uprightOrientation
      return (index, max(width, height), hasAlpha, orientation)
    }
    guard let largest = frames.max(by: { $0.side < $1.side }) else { return nil }
    if !largest.hasAlpha || largest.side <= shownSide {
      return scaledByImageIO(source, index: largest.index, maxSide: min(largest.side, shownSide))
    }
    let full: CGImage? =
      if largest.orientation == uprightOrientation {
        CGImageSourceCreateImageAtIndex(source, largest.index, options)
      } else {
        scaledByImageIO(source, index: largest.index, maxSide: largest.side)
      }
    guard let full, full.width > 0, full.height > 0 else { return nil }
    return downscale(full, maxSide: shownSide)
  }

  static func scaledByImageIO(_ source: CGImageSource, index: Int, maxSide: Int) -> CGImage? {
    let shown = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: maxSide,
    ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, index, shown)
  }

  static func fitWithin(width: Int, height: Int, maxSide: Int) -> (width: Int, height: Int) {
    guard maxSide > 0, width > 0, height > 0 else { return (0, 0) }
    if width <= maxSide && height <= maxSide { return (width, height) }
    let scale = Double(maxSide) / Double(max(width, height))
    let fit: (Int) -> Int = { min(max(Int((Double($0) * scale).rounded()), 1), maxSide) }
    return (fit(width), fit(height))
  }

  static func downscale(_ image: CGImage, maxSide: Int) -> CGImage? {
    let target = fitWithin(width: image.width, height: image.height, maxSide: maxSide)
    guard target.width > 0, target.height > 0 else { return nil }
    let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    guard let context = CGContext(
      data: nil,
      width: target.width,
      height: target.height,
      bitsPerComponent: 8,
      bytesPerRow: 0,
      space: colorSpace,
      bitmapInfo: bitmapInfo
    ) else { return nil }
    context.interpolationQuality = .medium
    context.draw(image, in: CGRect(x: 0, y: 0, width: target.width, height: target.height))
    return context.makeImage()
  }
}
