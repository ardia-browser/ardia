#if os(iOS)
import ArdiaDesign
import SwiftUI

struct LinkRow<Subtitle: View>: View {
  let title: String
  let url: String?
  @ViewBuilder let subtitle: Subtitle

  @Environment(\.dynamicTypeSize) private var typeSize
  @ScaledMetric(relativeTo: .body) private var icon: CGFloat = 20

  var body: some View {
    HStack(spacing: Spacing.small) {
      Favicon(image: nil, pageURL: url, size: min(icon, 40))
      VStack(alignment: .leading, spacing: 2) {
        Text(title)
          .font(.body)
          .foregroundStyle(.primary)
          .lineLimit(typeSize >= .accessibility1 ? 3 : 1)
        subtitle
          .font(.footnote)
          .foregroundStyle(.secondary)
          .lineLimit(typeSize >= .accessibility1 ? 2 : 1)
      }
    }
    .padding(.vertical, 5)
    .contentShape(.rect)
  }
}
#endif
