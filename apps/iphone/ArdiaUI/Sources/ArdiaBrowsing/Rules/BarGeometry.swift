import ArdiaDesign
import CoreGraphics

nonisolated public struct BarGeometry: Hashable, Sendable {
  public static let pillHeight: CGFloat = 30
  public static let pillMaxWidth: CGFloat = 240
  public static let pillHitHeight: CGFloat = 44
  public static let foldScale: CGFloat = 0.62
  public static let pageBottomSlot: CGFloat = 75

  public let screen: CGSize
  public let insets: BarInsets
  public let safeLeading: CGFloat
  public let safeTrailing: CGFloat
  public let control: CGFloat

  public init(screen: CGSize, safeLeading: CGFloat = 0, safeTrailing: CGFloat = 0, model: String? = nil, fontScale: CGFloat = 1) {
    self.screen = screen
    insets = BarInsets(screen: screen, model: model)
    self.safeLeading = safeLeading
    self.safeTrailing = safeTrailing
    control = Self.control(fontScale: fontScale)
  }

  public static let textGrowthShare: CGFloat = 0.6

  public static func control(fontScale: CGFloat) -> CGFloat {
    let scale = min(max(fontScale, 1), DynamicTypeCap.chrome)
    return (BarInsets.control * (1 + (scale - 1) * textGrowthShare)).rounded()
  }

  public var gap: CGFloat { insets.gap }
  public var leadingInset: CGFloat { insets.sideInset(safeSide: safeLeading) }
  public var trailingInset: CGFloat { insets.sideInset(safeSide: safeTrailing) }
  public var centerY: CGFloat { screen.height - insets.edge - control / 2 }

  public var row: CGRect {
    CGRect(
      x: leadingInset,
      y: screen.height - insets.edge - control,
      width: max(screen.width - leadingInset - trailingInset, control * 3 + gap * 2),
      height: control
    )
  }

  public var tabsButton: CGRect { CGRect(x: row.minX, y: row.minY, width: control, height: control) }

  public var plusButton: CGRect { CGRect(x: row.maxX - control, y: row.minY, width: control, height: control) }

  public var address: CGRect {
    CGRect(x: tabsButton.maxX + gap, y: row.minY, width: max(plusButton.minX - gap - tabsButton.maxX - gap, 0), height: control)
  }

  public func pill(width contentWidth: CGFloat, shift: CGFloat = 0) -> CGRect {
    let width = min(max(contentWidth, Self.pillHeight), Self.pillMaxWidth)
    return CGRect(x: (screen.width - width) / 2 + shift, y: centerY - Self.pillHeight / 2, width: width, height: Self.pillHeight)
  }

  public var sideSlide: CGFloat { control + gap }

  public var barTop: CGFloat { row.minY }

  public var toastAnchorBottom: CGFloat { insets.edge + control }
}
