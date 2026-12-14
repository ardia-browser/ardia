#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import SwiftUI

struct PageCover: View {
  let core: CoreTab
  let page: PageState?
  let image: Image?

  @Environment(\.colorScheme) private var colorScheme

  static func isShown(hasPainted: Bool, isOnScreen: Bool) -> Bool {
    !(hasPainted && isOnScreen)
  }

  var body: some View {
    ZStack(alignment: .top) {
      if let image {
        TabFace.fill
        image
          .resizable()
          .aspectRatio(contentMode: .fill)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
          .clipped()
      } else {
        PageTabFace(title: title, host: host, pageURL: page?.url?.absoluteString ?? core.url)
          .environment(\.colorScheme, core.isPrivate ? .dark : colorScheme)
      }
    }
    .ignoresSafeArea()
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(String(localized: "Loading \(title)"))
  }

  private var host: String {
    if let page, !page.barHost.isEmpty { return page.barHost }
    return URL(string: core.url)?.host() ?? ""
  }

  private var title: String {
    if let page, !page.title.isEmpty { return page.title }
    if !core.title.isEmpty { return core.title }
    return host
  }
}
#endif
