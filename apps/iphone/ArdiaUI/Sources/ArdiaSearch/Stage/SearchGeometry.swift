import ArdiaDesign
import CoreGraphics

nonisolated enum SearchGeometry {
  static let fieldBaseHeight: CGFloat = 47.5
  static let fieldMinimumHeight: CGFloat = 45
  static let fieldGap: CGFloat = Spacing.tight
  static let fieldInset: CGFloat = fieldGap
  static let keyboardCornerRadius: CGFloat = 32
  static let keyboardTuck: CGFloat = 2 * keyboardCornerRadius
  static let fieldLeading: CGFloat = Spacing.small
  static let fieldTrailing: CGFloat = Spacing.tight
  static let accessorySpacing: CGFloat = Spacing.tight
  static let accessoryGlyph: CGFloat = 20 * SymbolSlot.pointsPerSide
  static let clearGap: CGFloat = Spacing.tight
  static let voiceLead: CGFloat = Spacing.small
  static let phoneResultsTop: CGFloat = Spacing.small
  static let phoneFadeHeight: CGFloat = Spacing.large
  static let phoneTopMargin: CGFloat = 88
  static let phoneMaxPanelHeight: CGFloat = 310
  static let tuckDrop: CGFloat = 36
  static let hostLeading: CGFloat = 13
  static let noAnchorWidthShare: CGFloat = 0.6
  static let departLift: CGFloat = 120
  static let glyphLanding: CGFloat = fieldLeading + 3
  static let symbolGlyph: CGFloat = 18

  static func fieldHeight(fontScale: CGFloat) -> CGFloat {
    max(fieldBaseHeight * min(max(fontScale, 1), DynamicTypeCap.chrome), fieldMinimumHeight)
  }

  static func fieldFrame(container: CGSize, height: CGFloat, safeTop: CGFloat) -> CGRect {
    let gap = min(fieldInset, max(container.height - safeTop - height, 0))
    return CGRect(
      x: fieldInset,
      y: max(container.height - gap - height, 0),
      width: max(container.width - 2 * fieldInset, 0),
      height: height
    )
  }

  static func leadFrame(anchor: CGRect?, field: CGRect) -> CGRect {
    if let anchor, anchor.width > 0, anchor.height > 0 {
      return anchor
    }
    let width = field.width * noAnchorWidthShare
    return CGRect(x: field.midX - width / 2, y: field.minY + tuckDrop, width: width, height: field.height)
  }

  static let foldSlop: CGFloat = HitTarget.minimum / 2

  static func foldTarget(_ frame: CGRect) -> CGRect {
    frame.insetBy(dx: -foldSlop, dy: -foldSlop)
  }

  static func morphFrame(from lead: CGRect, to field: CGRect, progress: CGFloat) -> CGRect {
    CGRect(
      x: lead.minX + (field.minX - lead.minX) * progress,
      y: lead.minY + (field.minY - lead.minY) * progress,
      width: max(lead.width + (field.width - lead.width) * progress, 0),
      height: max(lead.height + (field.height - lead.height) * progress, 0)
    )
  }
}
