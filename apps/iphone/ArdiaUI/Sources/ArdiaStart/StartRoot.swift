import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct StartRoot: View {
  @Environment(AppModel.self) private var model
  @Environment(\.colorScheme) private var scheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.haptics) private var haptics
  @State private var dropTargeted = false

  private let syncEnabled: Bool

  public init(syncEnabled: Bool = false) {
    self.syncEnabled = syncEnabled
  }

  private var searching: Bool { model.shell.search != nil }
  private var incognito: Bool { model.isIncognito }

  public var body: some View {
    GeometryReader { proxy in
      let screen = CGSize(
        width: proxy.size.width + proxy.safeAreaInsets.leading + proxy.safeAreaInsets.trailing,
        height: proxy.size.height + proxy.safeAreaInsets.top + proxy.safeAreaInsets.bottom
      )
      let insets = BarInsets(screen: screen)
      let side = insets.sideInset(safeSide: max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing))
      ZStack(alignment: .bottom) {
        SpaceGradient(look: model.spaceLook, incognito: incognito, dark: scheme == .dark)
        StartAppIcon(incognito: incognito) { openSearch(anchor: nil) }
          .scaleEffect(dropTargeted && !reduceMotion ? StartDrop.targetScale : 1)
          .animation(Motion.snap.animation(reduceMotion: reduceMotion), value: dropTargeted)
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .padding(.bottom, insets.barTopFromBottom)
          .opacity(searching ? 0 : 1)
          .scaleEffect(searching && !reduceMotion ? 0.96 : 1)
          .animation(reduceMotion ? Motion.fade : Motion.contentHide.animation, value: searching)
          .allowsHitTesting(!searching)
          .accessibilityHidden(searching)
        StartBar(
          leading: StartLeading.choose(hasTabs: hasTabs, syncEnabled: syncEnabled),
          plusWidth: StartPlusWidth.width(span: screen.width - 2 * side, control: BarInsets.control, gap: insets.gap),
          gap: insets.gap,
          incognito: incognito,
          searching: searching,
          hidesPlusGlass: model.shell.search?.anchor == .startPlus,
          actions: StartBarActions(
            leading: openLeading,
            plus: { openSearch(anchor: .startPlus) },
            menu: perform,
            settings: { model.send(.present(.settings(page: nil))) }
          )
        )
        .padding(.horizontal, side)
        .padding(.bottom, insets.edge)
      }
      .ignoresSafeArea()
      .dropDestination(for: URL.self, isEnabled: !searching) { urls, _ in openDropped(urls) }
      .modifier(StartDropTargeting(isTargeted: $dropTargeted))
      .accessibilityDropPoint(.center, description: "Open Link", isEnabled: !searching)
      .onAppear { model.toastAnchor = .barTop(fromBottom: insets.barTopFromBottom) }
    }
    .background {
      Button("New Tab") { openSearch(anchor: .startPlus) }
        .keyboardShortcut("l", modifiers: .command)
        .hidden()
        .accessibilityHidden(true)
    }
  }

  private var hasTabs: Bool {
    model.tabs.tabs.contains { $0.isPrivate == incognito }
  }

  private func openLeading() {
    switch StartLeading.choose(hasTabs: hasTabs, syncEnabled: syncEnabled) {
    case .tabs: model.send(.openDeck)
    case .spaces: model.send(.present(.spaces))
    case .archive: model.send(.present(.archive))
    }
  }

  private func openDropped(_ urls: [URL]) {
    dropTargeted = false
    guard let link = DroppedLink.first(urls),
      let url = try? model.core.validateExternalUrl(link.absoluteString, source: .pasted), url.kind == .web
    else { return }
    haptics?.play(.commit)
    model.openPage(url, isPrivate: incognito)
  }

  private func openSearch(anchor: SearchAnchorID?) {
    guard !searching else { return }
    model.send(.openSearch(SearchSession(anchor: anchor, incognito: incognito)))
  }

  private func perform(_ item: StartPlusMenuItem) {
    switch item {
    case .newTab:
      model.isIncognito = false
      openSearch(anchor: .startPlus)
    case .newIncognitoTab:
      model.isIncognito = true
      openSearch(anchor: .startPlus)
    case .reopenClosedTab:
      break
    }
  }
}
