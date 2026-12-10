import ArdiaSystem
import Foundation
import ImageIO
import UIKit

nonisolated enum FaviconFetcher {
  static let byteLimit = 256 * 1024
  static let pixelSide = 120
  static let timeout: TimeInterval = 2
  static let paths = ["/apple-touch-icon.png", "/favicon.ico"]

  @concurrent
  static func icon(for link: CheckedLink) async -> UIImage? {
    guard var components = URLComponents(string: link.url), components.scheme == "https", components.host != nil else { return nil }
    components.query = nil
    components.fragment = nil
    let configuration = URLSessionConfiguration.ephemeral
    configuration.timeoutIntervalForRequest = timeout
    configuration.timeoutIntervalForResource = timeout * 2
    configuration.httpCookieStorage = nil
    configuration.httpShouldSetCookies = false
    configuration.urlCache = nil
    let session = URLSession(configuration: configuration)
    defer { session.invalidateAndCancel() }
    for path in paths {
      components.path = path
      guard let url = components.url, let image = await fetch(url, session: session) else { continue }
      return image
    }
    return nil
  }

  static func fetch(_ url: URL, session: URLSession) async -> UIImage? {
    guard let (bytes, response) = try? await session.bytes(from: url),
      let http = response as? HTTPURLResponse, http.statusCode == 200, http.url?.scheme == "https",
      response.expectedContentLength <= Int64(byteLimit)
    else { return nil }
    var data = Data()
    do {
      for try await byte in bytes {
        data.append(byte)
        if data.count > byteLimit { return nil }
      }
    } catch {
      return nil
    }
    return thumbnail(data)
  }

  static func thumbnail(_ data: Data) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceShouldCacheImmediately: true,
      kCGImageSourceThumbnailMaxPixelSize: pixelSide,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary), image.width >= 16 else { return nil }
    return UIImage(cgImage: image)
  }
}
