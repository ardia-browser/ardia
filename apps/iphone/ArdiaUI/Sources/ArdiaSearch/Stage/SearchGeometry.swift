import ArdiaDesign
import CoreGraphics

nonisolated enum SearchGeometry {
  static let fieldBaseHeight: CGFloat = 47.5
  static let fieldMinimumHeight: CGFloat = 45
  static let fieldSideInset: CGFloat = 16
  static let fieldKeyboardGap: CGFloat = 8
  static let fieldLeading: CGFloat = 20
  static let fieldTrailing: CGFloat = 8
  static let accessorySpacing: CGFloat = 8
  static let accessoryGlyph: CGFloat = 20
  static let companionTop: CGFloat = 8
  static let rowsSide: CGFloat = 16
  static let tuckDrop: CGFloat = 36
  static let tuckScale: CGFloat = 0.94
  static let noAnchorWidthShare: CGFloat = 0.6
  static let departLift: CGFloat = 120

  static func fieldHeight(fontScale: CGFloat) -> CGFloat {
    max(fieldBaseHeight * min(max(fontScale, 1), DynamicTypeCap.chrome), fieldMinimumHeight)
  }

  static func fieldFrame(container: CGSize, height: CGFloat, bottomInset: CGFloat) -> CGRect {
    CGRect(
      x: fieldSideInset,
      y: container.height - bottomInset - fieldKeyboardGap - height,
      width: max(container.width - 2 * fieldSideInset, 0),
      height: height
    )
  }

  static func leadFrame(anchor: CGRect?, field: CGRect) -> CGRect {
    if let anchor, anchor.width > 0, anchor.height > 0 { return anchor }
    let width = field.width * noAnchorWidthShare
    return CGRect(x: field.midX - width / 2, y: field.minY + tuckDrop, width: width, height: field.height)
  }

  static func travelsDirect(anchor: CGRect, field: CGRect) -> Bool {
    abs(anchor.midX - field.midX) > 8
  }
}
