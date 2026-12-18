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
  @State private var caption: PageCoverCaption

  init(core: CoreTab, page: PageState?, image: Image?, storedTitle: String?) {
    self.core = core
    self.page = page
    self.image = image
    let host = page.map(\.barHost).flatMap { $0.isEmpty ? nil : $0 } ?? URL(string: core.url)?.host() ?? ""
    _caption = State(initialValue: PageCoverCaption(stored: storedTitle, coreTitle: core.title, pageTitle: page?.title ?? "", host: host))
  }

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
        PageTabFace(title: caption.title, host: caption.host, pageURL: page?.url?.absoluteString ?? core.url)
          .environment(\.colorScheme, core.isPrivate ? .dark : colorScheme)
      }
    }
    .ignoresSafeArea()
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(String(localized: "Loading \(caption.title)"))
  }
}
#endif
