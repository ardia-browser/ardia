#if os(iOS)
  import SwiftUI
  import UIKit

  struct SharePageHeader: View {
    let item: SharedItem
    let icon: Image?
    @ScaledMetric(relativeTo: .headline) private var side: CGFloat = 44
    @Environment(\.dynamicTypeSize) private var typeSize

    private var tileSide: CGFloat { min(side, 64) }

    var body: some View {
      let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 10)) : AnyLayout(HStackLayout(spacing: 14))
      layout {
        tile
        VStack(alignment: .leading, spacing: 2) {
          Text(verbatim: item.displayTitle)
            .font(.headline)
            .lineLimit(typeSize.isAccessibilitySize ? 5 : 2)
          if let host = item.link?.host, !host.isEmpty, host != item.displayTitle {
            Text(verbatim: host)
              .font(.subheadline)
              .foregroundStyle(.secondary)
              .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
              .truncationMode(.middle)
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
      }
      .padding(.vertical, 4)
      .accessibilityElement(children: .combine)
    }

    private var tile: some View {
      ZStack {
        RoundedRectangle(cornerRadius: tileSide * 0.27, style: .continuous)
          .fill(Color(uiColor: .tertiarySystemFill))
        if let icon {
          icon.resizable().interpolation(.high).scaledToFill()
        } else if let letter = ShareTargets.initial(of: item.link?.host ?? "") {
          Text(verbatim: letter)
            .font(.system(size: tileSide * 0.46, weight: .semibold, design: .rounded))
            .foregroundStyle(.secondary)
        } else {
          Image(systemName: "globe")
            .font(.system(size: tileSide * 0.46, weight: .medium))
            .foregroundStyle(.secondary)
        }
      }
      .frame(width: tileSide, height: tileSide)
      .clipShape(.rect(cornerRadius: tileSide * 0.27, style: .continuous))
      .accessibilityHidden(true)
    }
  }
#endif
