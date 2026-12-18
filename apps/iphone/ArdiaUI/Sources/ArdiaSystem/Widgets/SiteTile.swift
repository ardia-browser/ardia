#if os(iOS)
  import ArdiaDesign
  import SwiftUI
  import WidgetKit

  struct SiteTile: View {
    let tab: SystemTab
    var side: CGFloat = 22
    var letter: String? = nil

    var body: some View {
      ZStack {
        RoundedRectangle(cornerRadius: side * FaviconSize.cornerShare, style: .continuous).fill(Self.fill(for: tab))
        let shown = letter ?? tab.siteLetter
        Group {
          if shown.isEmpty {
            Image(systemName: "globe").font(.system(size: side * FaviconSize.globeShare))
          } else {
            Text(verbatim: shown).font(.system(size: side * FaviconSize.letterShare, weight: .semibold, design: .rounded))
          }
        }
        .foregroundStyle(.white)
      }
      .frame(width: side, height: side)
      .widgetAccentable()
      .accessibilityHidden(true)
    }

    static func fill(for tab: SystemTab) -> LinearGradient {
      LinearGradient(colors: Monogram(pageURL: tab.url).colors.map { RGBA($0).color }, startPoint: .top, endPoint: .bottom)
    }
  }
#endif
