#if canImport(UIKit)
import ArdiaDesign
import SwiftUI

struct TabCountGlyph: View {
  static let side: CGFloat = 21
  static let stroke: CGFloat = 1.75
  static let stackLine: CGFloat = 1.5
  static let corner = Radius.badge
  static let textSize = TextRole.tiny.referenceSize

  let count: Int
  var isGroup = false

  var body: some View {
    VStack(spacing: 1.5) {
      if isGroup {
        Capsule()
          .frame(width: 10, height: Self.stackLine)
        Capsule()
          .frame(width: 15, height: Self.stackLine)
      }
      Text(TabCountText.shown(count))
        .font(.system(size: Self.textSize, weight: .semibold).monospacedDigit())
        .lineLimit(1)
        .fixedSize()
        .padding(.horizontal, 3)
        .frame(minWidth: Self.side, minHeight: Self.side, maxHeight: Self.side)
        .overlay {
          RoundedRectangle(cornerRadius: Self.corner, style: .continuous)
            .strokeBorder(lineWidth: Self.stroke)
        }
    }
    .accessibilityHidden(true)
  }
}
#endif
