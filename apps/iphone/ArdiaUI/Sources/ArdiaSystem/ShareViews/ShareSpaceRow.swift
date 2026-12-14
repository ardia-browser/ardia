#if os(iOS)
  import SwiftUI

  struct ShareSpaceRow<Glyph: View>: View {
    let name: String
    let color: String?
    let isSelected: Bool
    @ViewBuilder var glyph: Glyph
    let select: () -> Void
    @ScaledMetric(relativeTo: .body) private var side: CGFloat = 30

    private var markSide: CGFloat { min(side, 36) }

    var body: some View {
      Button(action: select) {
        HStack(spacing: 12) {
          Circle()
            .fill(SpaceSwatch.color(for: color))
            .overlay {
              glyph
                .font(.system(size: markSide * 0.48, weight: .semibold))
                .foregroundStyle(SpaceSwatch.label(for: color))
            }
            .frame(width: markSide, height: markSide)
            .accessibilityHidden(true)
          Text(verbatim: name)
            .foregroundStyle(Color.primary)
          Spacer(minLength: 8)
          Image(systemName: "checkmark")
            .font(.body.weight(.semibold))
            .foregroundStyle(SpaceSwatch.color(for: color))
            .opacity(isSelected ? 1 : 0)
            .scaleEffect(isSelected ? 1 : 0.6)
            .animation(.snappy(duration: 0.2), value: isSelected)
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            .accessibilityHidden(true)
        }
        .contentShape(.rect)
      }
      .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
  }
#endif
