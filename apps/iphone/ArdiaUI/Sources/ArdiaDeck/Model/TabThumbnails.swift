import CoreGraphics
import Foundation
import ImageIO
import Observation
import Synchronization

nonisolated public final class TabThumbnails: Sendable {
  public typealias Locate = @Sendable (String) -> URL?

  private struct Cache {
    var images: [String: CGImage] = [:]
    var order: [String] = []
    var latest: [String: String] = [:]
  }

  private let locate: Locate
  private let cache = Mutex(Cache())
  private let limit: Int

  public init(limit: Int = 40, locate: @escaping Locate = { _ in nil }) {
    self.locate = locate
    self.limit = max(limit, 1)
  }

  public func cached(_ id: String, version: String) -> CGImage? {
    cache.withLock { $0.images[id + "|" + version] }
  }

  public func latest(_ id: String) -> CGImage? {
    cache.withLock { cache in cache.latest[id].flatMap { cache.images[$0] } }
  }

  public func forget(_ id: String) {
    cache.withLock { cache in
      cache.latest[id] = nil
      let keys = cache.images.keys.filter { $0.hasPrefix(id + "|") }
      for key in keys { cache.images[key] = nil }
      cache.order.removeAll { $0.hasPrefix(id + "|") }
    }
  }

  public func removeAll() {
    cache.withLock { $0 = Cache() }
  }

  @concurrent
  public func load(_ id: String, maxPixel: Int) async -> CGImage? {
    guard let url = locate(id) else { return nil }
    let version = Self.version(of: url)
    let key = id + "|" + version
    if let hit = cache.withLock({ cache -> CGImage? in
      guard let image = cache.images[key] else { return nil }
      cache.latest[id] = key
      return image
    }) { return hit }
    guard !Task.isCancelled, let image = Self.decode(url, maxPixel: maxPixel) else { return nil }
    cache.withLock { cache in
      cache.images[key] = image
      cache.latest[id] = key
      cache.order.removeAll { $0 == key }
      cache.order.append(key)
      while cache.order.count > limit {
        let evicted = cache.order.removeFirst()
        cache.images[evicted] = nil
      }
    }
    return image
  }

  public static func version(of url: URL) -> String {
    let values = try? url.resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey])
    let stamp = values?.contentModificationDate?.timeIntervalSince1970 ?? 0
    return "\(Int(stamp * 1000))-\(values?.fileSize ?? 0)"
  }

  static func decode(_ url: URL, maxPixel: Int) -> CGImage? {
    let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions) else { return nil }
    let options = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: max(maxPixel, 16),
    ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options)
  }
}
