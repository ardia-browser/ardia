#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  struct MacTabRow: View {
    let tab: SystemTab
    private let tile: CGFloat = 22

    var body: some View {
      HStack(spacing: 10) {
        ZStack {
          RoundedRectangle(cornerRadius: tile * FaviconSize.cornerShare, style: .continuous).fill(SiteTile.fill(for: tab))
          Text(verbatim: tab.siteLetter)
            .font(.system(size: tile * FaviconSize.letterShare, weight: .semibold, design: .rounded))
            .foregroundStyle(.white)
        }
        .frame(width: tile, height: tile)
        .accessibilityHidden(true)
        VStack(alignment: .leading, spacing: 0) {
          Text(verbatim: tab.displayTitle)
            .font(.subheadline.weight(.medium))
            .foregroundStyle(.primary)
            .lineLimit(1)
          if let host = tab.subtitle {
            Text(verbatim: host)
              .font(.caption2)
              .foregroundStyle(.secondary)
              .lineLimit(1)
          }
        }
        Spacer(minLength: 0)
      }
      .contentShape(.rect)
    }
  }
#endif
