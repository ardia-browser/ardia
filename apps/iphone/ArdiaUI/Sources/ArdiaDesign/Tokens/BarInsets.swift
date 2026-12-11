import CoreGraphics

nonisolated public struct BarInsets: Hashable, Sendable {
  public static let control: CGFloat = 48
  public static let squareInset: CGFloat = 16
  public static let concentricGap: CGFloat = 12

  public let edge: CGFloat
  public let gap: CGFloat
  public let displayCorner: DisplayCorner?

  public init(displayCorner: DisplayCorner?, control: CGFloat = BarInsets.control) {
    self.displayCorner = displayCorner
    if let corner = displayCorner, corner.radius - control / 2 >= Self.squareInset {
      edge = max(Self.squareInset, Self.cornerEdge(radius: corner.radius, control: control))
      gap = Self.concentricGap
    } else {
      edge = Self.squareInset
      gap = Self.squareInset
    }
  }

  public init(screen size: CGSize, model: String? = nil, control: CGFloat = BarInsets.control) {
    self.init(displayCorner: DisplayCorner.resolve(screen: size, model: model), control: control)
  }

  public var isConcentric: Bool { gap == Self.concentricGap }

  static func cornerEdge(radius: CGFloat, control: CGFloat) -> CGFloat {
    let reach = radius - control / 2
    return (reach - (reach - concentricGap) / 2.squareRoot()).rounded()
  }

  public var barCenterFromBottom: CGFloat { edge + Self.control / 2 }

  public var barTopFromBottom: CGFloat { edge + Self.control }

  public func sideInset(safeSide: CGFloat) -> CGFloat { safeSide + edge }
}
