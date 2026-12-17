#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  struct MacTabRow: View {
    let tab: SystemTab
    var compact = false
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
        if compact {
          ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
              title.fixedSize()
              Spacer(minLength: 0)
              if let host = tab.subtitle {
                Text(verbatim: host)
                  .font(.caption)
                  .foregroundStyle(.secondary)
                  .lineLimit(1)
                  .fixedSize()
              }
            }
            title
          }
        } else {
          VStack(alignment: .leading, spacing: 0) {
            title
            if let host = tab.subtitle {
              Text(verbatim: host)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
          }
        }
        Spacer(minLength: 0)
      }
      .contentShape(.rect)
    }

    private var title: some View {
      Text(verbatim: tab.displayTitle)
        .font(.subheadline.weight(.medium))
        .foregroundStyle(.primary)
        .lineLimit(1)
    }
  }
#endif
