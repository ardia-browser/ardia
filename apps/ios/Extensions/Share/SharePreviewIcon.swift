import ArdiaDesign
import Foundation
import Observation
import UIKit

@MainActor
@Observable
final class SharePreviewIconBox {
  var image: UIImage?
}

nonisolated enum SharePreviewIcon {
  static let pixelSide = 120

  static func load(from items: [NSExtensionItem], into box: SharePreviewIconBox) {
    guard let provider = items.lazy.flatMap({ $0.attachments ?? [] }).first else { return }
    let options = [NSItemProviderPreferredImageSizeKey: NSValue(cgSize: CGSize(width: pixelSide, height: pixelSide))]
    provider.loadPreviewImage(options: options) { item, _ in
      let image = thumbnail(item)
      Task { @MainActor in box.image = image }
    }
  }

  static func thumbnail(_ item: (any NSSecureCoding)?) -> UIImage? {
    let image: UIImage?
    switch item {
    case let shared as UIImage:
      image = shared.cgImage.flatMap { WebImage.extensionThumbnail($0, maxSide: pixelSide) }
        .map { UIImage(cgImage: $0, scale: 1, orientation: shared.imageOrientation) }
    case let bytes as Data: image = thumbnail(of: bytes)
    case let url as URL where url.isFileURL: image = (try? Data(contentsOf: url, options: .mappedIfSafe)).flatMap(thumbnail(of:))
    default: image = nil
    }
    return image.flatMap { $0.size.width >= 16 ? $0 : nil }
  }

  private static func thumbnail(of data: Data) -> UIImage? {
    WebImage.extensionThumbnail(data, maxSide: pixelSide).map { UIImage(cgImage: $0) }
  }
}
