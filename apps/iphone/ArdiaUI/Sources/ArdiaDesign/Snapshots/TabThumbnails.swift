import CoreGraphics
import Foundation
import ImageIO
import Synchronization

nonisolated public final class TabThumbnails: Sendable {
  public typealias Locate = @Sendable (String) -> URL?

  public static let defaultCostLimit = 48 * 1024 * 1024

  private let locate: Locate
  private let cache: Mutex<CostCache<CGImage>>

  public init(costLimit: Int = TabThumbnails.defaultCostLimit, locate: @escaping Locate = { _ in nil }) {
    self.locate = locate
    cache = Mutex(CostCache(limit: costLimit))
  }

  public var totalCost: Int { cache.withLock { $0.totalCost } }

  public func cached(_ id: String, version: String) -> CGImage? {
    cache.withLock { $0.peek(Self.key(id, version)) }
  }

  public func forget(_ id: String) {
    cache.withLock { cache in
      _ = cache.removeAll { $0.hasPrefix(id + "|") }
    }
  }

  public func removeAll() {
    cache.withLock { cache in
      _ = cache.removeAll { _ in true }
    }
  }

  @concurrent
  public func load(_ id: String, maxPixel: Int) async -> CGImage? {
    guard let url = locate(id) else { return nil }
    let version = Self.version(of: url)
    let key = Self.key(id, version)
    if let hit = cache.withLock({ $0.value(for: key) }) { return hit }
    guard !Task.isCancelled, let image = Self.decode(url, width: maxPixel) else { return nil }
    cache.withLock { cache in
      _ = cache.removeAll { $0.hasPrefix(id + "|") && $0 != key }
      _ = cache.insert(image, for: key, cost: Self.cost(of: image))
    }
    return image
  }

  public static func cost(of image: CGImage) -> Int {
    image.bytesPerRow * image.height
  }

  public static func version(of url: URL) -> String {
    let values = try? url.resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey])
    let stamp = values?.contentModificationDate?.timeIntervalSince1970 ?? 0
    return "\(Int(stamp * 1000))-\(values?.fileSize ?? 0)"
  }

  static func key(_ id: String, _ version: String) -> String {
    id + "|" + version
  }

  static func decode(_ url: URL, width: Int) -> CGImage? {
    let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions) else { return nil }
    let options = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: longestSide(of: source, width: max(width, 16)),
    ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options)
  }

  static func longestSide(of source: CGImageSource, width: Int) -> Int {
    guard let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let pixelWidth = properties[kCGImagePropertyPixelWidth] as? Int,
      let pixelHeight = properties[kCGImagePropertyPixelHeight] as? Int,
      pixelWidth > 0, pixelHeight > 0
    else { return width }
    let scaled = Int((Double(width) * Double(max(pixelWidth, pixelHeight)) / Double(pixelWidth)).rounded(.up))
    return min(scaled, max(pixelWidth, pixelHeight))
  }
}
