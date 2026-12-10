import ArdiaDesign
import Foundation

nonisolated public struct PageZoom: Hashable, Sendable {
  public static let steps: [Double] = [0.5, 0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2, 3]
  public static let standard = PageZoom(index: 3)

  public let index: Int

  public init(index: Int) {
    self.index = min(max(index, 0), Self.steps.count - 1)
  }

  public var scale: Double { Self.steps[index] }
  public var percent: Int { Int((scale * 100).rounded()) }
  public var canZoomIn: Bool { index < Self.steps.count - 1 }
  public var canZoomOut: Bool { index > 0 }

  public func applying(_ change: PageZoomChange) -> PageZoom {
    switch change {
    case .zoomIn: PageZoom(index: index + 1)
    case .zoomOut: PageZoom(index: index - 1)
    case .reset: .standard
    }
  }
}
