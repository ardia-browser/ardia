import CoreGraphics
import Foundation

nonisolated struct FullPageSpot: Equatable {
  static let smallestShownShare: CGFloat = 0.25

  let page: Int
  let rect: CGRect

  init?(showing bounds: CGRect, of content: CGSize, in pages: [CGRect]) {
    let seen = bounds.intersection(CGRect(origin: .zero, size: content))
    guard !seen.isEmpty, let first = pages.first, first.width > 0 else { return nil }
    let scale = first.width / content.width
    var top = seen.minY * scale
    var index = 0
    while index < pages.count - 1, top >= pages[index].height {
      top -= pages[index].height
      index += 1
    }
    let sheet = pages[index]
    let wanted = seen.height * scale
    let height = min(wanted, sheet.height - top)
    let left = seen.minX * scale
    let width = min(seen.width * scale, sheet.width - left)
    guard height >= wanted * Self.smallestShownShare, width > 0 else { return nil }
    page = index
    rect = CGRect(x: sheet.minX + left, y: sheet.maxY - top - height, width: width, height: height)
  }

  static func pages(of pdf: Data) -> [CGRect] {
    guard let provider = CGDataProvider(data: pdf as CFData), let document = CGPDFDocument(provider), document.numberOfPages > 0 else { return [] }
    return (1...document.numberOfPages).compactMap { document.page(at: $0)?.getBoxRect(.mediaBox) }
  }
}
