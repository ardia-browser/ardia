#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  struct MacTabRow: View {
    let tab: SystemTab

    var body: some View {
      HStack(spacing: 10) {
        ZStack {
          RoundedRectangle(cornerRadius: 22 * FaviconSize.cornerShare, style: .continuous).fill(SiteTile.fill(for: tab))
          Text(verbatim: tab.siteLetter)
            .font(.system(size: 22 * FaviconSize.letterShare, weight: .semibold, design: .rounded))
            .foregroundStyle(.white)
        }
        .frame(width: 22, height: 22)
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
