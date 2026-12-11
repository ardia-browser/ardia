#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import SwiftUI
import UIKit
import WebKit

public struct BrowsingRoot: View {
  @Environment(AppModel.self) private var model
  @Environment(\.colorScheme) private var appScheme
  @Environment(\.scenePhase) private var scenePhase
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @Environment(\.deckTransition) private var deckTransition

  private let session: WebSession
  @State private var pillTapped = false
  @State private var pagerOffset: CGFloat = 0
  @State private var pullTravel: CGFloat = 0
  @State private var gesture: BarGestureKind = .undecided
  @State private var launched = false

  public init(session: WebSession = .shared) {
    self.session = session
  }

  public var body: some View {
    GeometryReader { proxy in
      let screen = CGSize(
        width: proxy.size.width + proxy.safeAreaInsets.leading + proxy.safeAreaInsets.trailing,
        height: proxy.size.height + proxy.safeAreaInsets.top + proxy.safeAreaInsets.bottom
      )
      let geometry = BarGeometry(
        screen: screen,
        safeLeading: proxy.safeAreaInsets.leading,
        safeTrailing: proxy.safeAreaInsets.trailing,
        fontScale: Typography.fontScale(for: dynamicTypeSize)
      )
      if let core = model.selectedTab {
        surface(core: core, geometry: geometry, safeTop: proxy.safeAreaInsets.top)
          .frame(width: screen.width, height: screen.height)
          .ignoresSafeArea()
      } else {
        Color(uiColor: .systemBackground).ignoresSafeArea()
      }
    }
    .onAppear {
      session.attach(model)
      session.sync(with: model.tabs)
    }
    .onChange(of: model.tabs) { _, tabs in session.sync(with: tabs) }
    .onChange(of: scenePhase) { _, phase in
      if phase == .background { session.sceneDidEnterBackground() }
    }
    .onReceive(NotificationCenter.default.publisher(for: UIApplication.didReceiveMemoryWarningNotification)) { _ in
      session.didReceiveMemoryWarning()
    }
    .onDisappear { session.parkLive() }
    .onChange(of: session.mediaTab?.state.media != nil, initial: true) { _, showing in
      if model.isMiniPlayerShowing != showing { model.isMiniPlayerShowing = showing }
    }
    .task { await runLaunchScript() }
  }

  @ViewBuilder
  private func surface(core: CoreTab, geometry: BarGeometry, safeTop: CGFloat) -> some View {
    let tab = session.tab(for: core)
    let page = tab.state
    let presentation = BarFoldInput(
      collapseEnabled: true,
      scrollDirection: page.scrollDirection,
      pillTapped: pillTapped,
      findOpen: page.isFindPresented,
      fullscreen: page.isFullscreen,
      failed: page.failure != nil
    ).presentation
    let bottomInset = presentation == .hidden ? 0 : BarGeometry.pageBottomSlot
    ZStack {
      Color.black
      pageStack(tab: tab, page: page, geometry: geometry, safeTop: safeTop, bottomInset: bottomInset)
      SoftEdgeFade(color: fadeColor(page))
        .frame(height: geometry.screen.height - fadeTop(geometry: geometry, presentation: presentation))
        .frame(maxHeight: .infinity, alignment: .bottom)
        .opacity(presentation == .hidden || page.failure != nil || !page.hasPainted || (model.shell.search != nil && !model.isSearchClosing) ? 0 : 1)
        .animation(.easeOut(duration: 0.2), value: presentation)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
      ScrollEdgeAnchor(scrollView: tab.webView?.scrollView)
        .frame(width: geometry.row.width, height: geometry.control)
        .position(x: geometry.row.midX, y: geometry.row.midY)
        .opacity(presentation == .expanded ? 1 : 0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
      PageBar(
        geometry: geometry,
        page: page,
        presentation: presentation,
        faces: faces(),
        recentTabs: recentTabs(excluding: core.id),
        tint: nil,
        lineColor: SpaceInk.loadingLine(for: model.spaceLook, dark: barScheme(page) == .dark, incognito: page.isPrivate),
        hiddenAnchor: model.shell.search?.anchor,
        downloads: session.downloads,
        snapshots: session.snapshots,
        actions: actions(tab: tab, core: core)
      )
      .environment(\.colorScheme, barScheme(page))
      .offset(y: pullTravel > 0 ? min(pullTravel, geometry.toastAnchorBottom + 4) * 0.6 : 0)
      .simultaneousGesture(barDrag(core: core, geometry: geometry), including: presentation == .expanded ? .all : .subviews)
      miniPlayer(geometry: geometry, presentation: presentation)
        .animation(Motion.layout.animation(reduceMotion: reduceMotion), value: miniPlayerState(presentation: presentation))
      if let offer = page.saveOffer {
        PasswordSaveBanner(offer: offer) { choice in
          withAnimation(reduceMotion ? Motion.fade : Motion.depart.animation) { tab.answerSave(offer, save: choice ?? false) }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .padding(.top, safeTop + 8)
        .transition(.opacity.combined(with: .offset(y: -18)))
      }
      if let summary = page.summary {
        SummaryStage(
          phase: summary, title: page.title, host: page.barHost, isPrivate: page.isPrivate,
          share: { text in TextShare.present(text) },
          close: { withAnimation(.smooth(duration: 0.45)) { tab.closeSummary() } }
        )
        .transition(.opacity.combined(with: .scale(scale: 0.96)))
        .zIndex(5)
      }
    }
    .animation(.easeOut(duration: 0.22), value: page.saveOffer)
    .animation(.smooth(duration: 0.5), value: page.summary == nil)
    .overlay(alignment: .bottom) {
      if let offer = page.loginOffer {
        PasswordFillPill(offer: offer, fill: { tab.fill($0) }, dismiss: { tab.dismissLoginOffer() })
          .padding(.bottom, geometry.screen.height - geometry.row.minY + 10)
          .transition(.opacity)
      }
    }
    .modifier(PageRequestPresenter(page: page))
    .userActivity(NSUserActivityTypeBrowsingWeb, isActive: !page.isPrivate && page.shareableURL != nil) { activity in
      activity.webpageURL = page.shareableURL
      activity.title = page.title
      activity.isEligibleForHandoff = true
    }
    .onChange(of: page.scrollDirection) { _, direction in
      if direction == .down { pillTapped = false }
    }
    .onChange(of: core.id) {
      pillTapped = false
      pagerOffset = 0
      session.show(core)
    }
    .task {
      await Task.yield()
      if session.liveTabID != model.selectedTab?.id, let selected = model.selectedTab { session.show(selected) }
    }
    .onChange(of: presentation, initial: true) { _, presentation in
      model.toastAnchor = presentation == .hidden ? .none : .barTop(fromBottom: presentation == .folded
        ? geometry.screen.height - geometry.pill(width: 0).minY
        : geometry.toastAnchorBottom)
    }
  }

  private func pageStack(tab: WebTab, page: PageState, geometry: BarGeometry, safeTop: CGFloat, bottomInset: CGFloat) -> some View {
    let width = geometry.screen.width
    let progress = PagerPhysics.progress(offset: pagerOffset, span: width)
    let corner = geometry.insets.displayCorner?.radius ?? 0
    let pull = pullScale
    return ZStack {
      if pagerOffset != 0, let neighbour = neighbour(of: tab.id, forward: pagerOffset < 0) {
        neighbourFace(neighbour)
          .clipShape(.rect(cornerRadius: corner, style: .continuous))
          .offset(x: pagerOffset + (pagerOffset < 0 ? width : -width))
          .zIndex(1)
      }
      ZStack {
        WebPageView(tab: tab, topInset: safeTop, bottomInset: bottomInset)
          .id(page.isLoaded ? "loaded" : "unloaded")
        if !page.hasPainted {
          PagePlaceholder(page: page, snapshot: session.snapshots.snapshot(for: tab.id))
            .transition(.opacity.animation(.easeOut(duration: 0.18)))
        }
        if let failure = page.failure {
          PageFailureView(failure: failure, isRetrying: page.isRetrying, retry: { tab.reload() }, visitAnyway: { tab.visitDespiteCertificate() })
            .padding(.bottom, bottomInset)
            .background(Color(uiColor: .systemBackground))
        }
        Color.black.opacity(Double(progress) * PagerPhysics.outgoingDim).allowsHitTesting(false)
      }
      .clipShape(.rect(cornerRadius: pagerOffset != 0 || pull < 1 ? corner : 0, style: .continuous))
      .scaleEffect((pagerOffset != 0 ? 1 - (1 - PagerPhysics.outgoingScale) * progress : 1) * pull, anchor: .center)
      .offset(x: pagerOffset * PagerPhysics.parallax)
      .modifier(DeckPose(transition: deckTransition, screen: geometry.screen))
      .allowsHitTesting(model.shell.sheet == nil && pagerOffset == 0)
      .accessibilityHidden(model.shell.sheet != nil)
    }
  }

  @ViewBuilder
  private func miniPlayer(geometry: BarGeometry, presentation: BarPresentation) -> some View {
    if let playing = session.mediaTab, let media = playing.state.media, presentation != .hidden, model.shell.search == nil {
      let fold = presentation == .folded ? 1.0 : 0.0
      let goTo = { if playing.id != model.selectedTab?.id { model.selectTab(id: playing.id) } else { playing.expandBar() } }
      MiniPlayer(tab: playing, media: media, geometry: geometry, fold: fold, goToTab: goTo)
        .animation(Motion.layout.animation(reduceMotion: reduceMotion), value: fold)
        .transition(reduceMotion ? .opacity : .asymmetric(insertion: .offset(y: 20).combined(with: .opacity), removal: .opacity))
      if presentation == .folded {
        let pill = geometry.pill(width: 0)
        MiniPlayerBeside(tab: playing, media: media)
          .position(x: geometry.row.maxX - 32, y: pill.midY)
          .transition(.opacity)
      }
    }
  }

  private func miniPlayerState(presentation: BarPresentation) -> MiniPlayerState {
    guard session.mediaTab?.state.media != nil, presentation != .hidden, model.shell.search == nil else { return .hidden }
    return presentation == .folded ? .beside : .card
  }

  private func fadeTop(geometry: BarGeometry, presentation: BarPresentation) -> CGFloat {
    presentation == .folded ? geometry.pill(width: 0).minY - SoftEdgeFade.lead : geometry.row.minY - SoftEdgeFade.lead
  }

  private func fadeColor(_ page: PageState) -> Color {
    if let background = page.backgroundColor ?? page.themeColor { return Color(rgb: background) }
    return barScheme(page) == .dark ? Color(white: 0.07) : .white
  }

  private var pullScale: CGFloat {
    guard deckTransition == nil, pullTravel > 0 else { return 1 }
    return 1 - 0.45 * min(DeckPullRules.progress(travel: pullTravel), 1.2)
  }

  private func neighbourFace(_ core: CoreTab) -> some View {
    ZStack {
      Color(uiColor: .systemBackground)
      if let image = session.snapshots.snapshot(for: core.id) {
        image.resizable().aspectRatio(contentMode: .fill).frame(maxHeight: .infinity, alignment: .top)
      } else {
        Favicon(image: nil, pageURL: core.url, size: FaviconSize.placeholder)
      }
    }
  }

  private func barScheme(_ page: PageState) -> ColorScheme {
    if page.isPrivate { return .dark }
    switch page.barTone {
    case .dark: return .dark
    case .light: return .light
    case nil: return appScheme
    }
  }

  private func sameKindTabs(isPrivate: Bool) -> [CoreTab] {
    model.tabs.tabs.filter { $0.isPrivate == isPrivate }
  }

  private func neighbour(of id: String, forward: Bool) -> CoreTab? {
    guard let current = model.tabs.tabs.first(where: { $0.id == id }) else { return nil }
    let line = sameKindTabs(isPrivate: current.isPrivate)
    guard let index = line.firstIndex(where: { $0.id == id }) else { return nil }
    let next = forward ? index + 1 : index - 1
    return line.indices.contains(next) ? line[next] : nil
  }

  private func faces() -> [TabStackGlyph.Face] {
    let ordered = model.tabs.tabs.sorted { $0.lastActiveMs < $1.lastActiveMs }
    return ordered.suffix(2).map { TabStackGlyph.Face(id: $0.id, isPrivate: $0.isPrivate) }
  }

  private func recentTabs(excluding id: String) -> [RecentTab] {
    model.tabs.tabs
      .filter { $0.id != id }
      .sorted { $0.lastActiveMs > $1.lastActiveMs }
      .prefix(8)
      .map { core in
        let host = NavigationPolicy.pageLink(core.url)?.host() ?? ""
        let title = !core.title.isEmpty ? core.title : (!host.isEmpty ? host : String(localized: "New Tab"))
        return RecentTab(id: core.id, title: title, isPrivate: core.isPrivate)
      }
  }

  private func barDrag(core: CoreTab, geometry: BarGeometry) -> some Gesture {
    DragGesture(minimumDistance: 10, coordinateSpace: .global)
      .onChanged { value in
        if gesture == .undecided {
          gesture = BarGestureRules.classify(
            translation: value.translation, pullEnabled: model.shell.search == nil, pagerEnabled: true
          )
          if gesture == .deckPull {
            deckTransition?.beginPull(
              tabID: core.id,
              pageFrame: CGRect(origin: .zero, size: geometry.screen),
              pageCorner: geometry.insets.displayCorner?.radius ?? 0
            )
          }
        }
        switch gesture {
        case .pager:
          let width = value.translation.width
          pagerOffset = neighbour(of: core.id, forward: width < 0) == nil ? PagerPhysics.rubberBand(width) : width
        case .deckPull:
          let travel = max(-value.translation.height, 0)
          if reduceMotion { return }
          if let deckTransition {
            deckTransition.updatePull(travel: travel, velocity: -value.velocity.height)
          } else {
            pullTravel = travel
          }
        case .undecided, .none:
          break
        }
      }
      .onEnded { value in
        defer { gesture = .undecided }
        switch gesture {
        case .pager:
          finishPager(core: core, velocity: value.velocity.width, span: geometry.row.width, width: geometry.screen.width)
        case .deckPull:
          let travel = max(-value.translation.height, 0)
          let upward = -value.velocity.height
          if reduceMotion {
            model.send(.openDeck)
            return
          }
          if let deckTransition {
            if deckTransition.endPull(travel: travel, velocity: upward) == .deck { model.send(.openDeck) }
          } else if DeckPullRules.lands(travel: travel, upwardVelocity: upward) {
            model.haptics.play(.commit)
            withAnimation(Motion.handoff.animation) { pullTravel = 0 }
            model.send(.openDeck)
          } else {
            withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) { pullTravel = 0 }
          }
        case .undecided, .none:
          break
        }
      }
  }

  private func finishPager(core: CoreTab, velocity: CGFloat, span: CGFloat, width: CGFloat) {
    let forward = pagerOffset < 0
    guard let target = neighbour(of: core.id, forward: forward),
      PagerPhysics.commits(offset: pagerOffset, velocity: velocity, span: span)
    else {
      withAnimation(Motion.handoff.animation(reduceMotion: reduceMotion)) { pagerOffset = 0 }
      return
    }
    model.haptics.play(.commit)
    let relative = Motion.relativeVelocity(Double(velocity), over: Double(width - abs(pagerOffset)))
    withAnimation(reduceMotion ? Motion.fade : Motion.handoff.animation(initialVelocity: relative)) {
      pagerOffset = forward ? -width : width
    } completion: {
      var instant = Transaction()
      instant.disablesAnimations = true
      withTransaction(instant) {
        model.selectTab(id: target.id)
        pagerOffset = 0
      }
    }
  }

  private func actions(tab: WebTab, core: CoreTab) -> BarActions {
    BarActions(
      openDeck: { model.send(.openDeck) },
      editAddress: {
        model.send(.openSearch(SearchSession(anchor: .address, query: tab.state.url?.absoluteString ?? "", incognito: tab.isPrivate)))
      },
      newTabSearch: { model.send(.openSearch(SearchSession(anchor: .barPlus, incognito: tab.isPrivate))) },
      pageMenu: { model.present(.pageMenu, from: .pageMenu) },
      expand: {
        pillTapped = true
        tab.expandBar()
      },
      copyLink: {
        guard let url = tab.state.shareableURL else { return }
        LinkPasteboard.copy(url, isPrivate: tab.isPrivate)
        model.toasts.show(.copiedLink())
      },
      share: {
        guard let url = tab.state.shareableURL else { return }
        model.send(.present(.share(url: url.absoluteString)))
      },
      pasteAndGo: { pasteAndGo(into: tab) },
      reload: { tab.reload() },
      selectTab: { id in model.selectTab(id: id) },
      closeTab: { model.closeTab(id: core.id) },
      newTab: { incognito in model.send(.openSearch(SearchSession(anchor: .barPlus, incognito: incognito))) },
      openDownloads: {
        session.downloads.markFailuresSeen()
        model.present(.library(.downloads), from: .downloads)
      },
      previousTab: { if let previous = neighbour(of: core.id, forward: false) { model.selectTab(id: previous.id) } },
      nextTab: { if let next = neighbour(of: core.id, forward: true) { model.selectTab(id: next.id) } }
    )
  }

  private func pasteAndGo(into tab: WebTab) {
    let pasteboard = UIPasteboard.general
    let text = pasteboard.url?.absoluteString ?? pasteboard.string ?? ""
    guard !text.isEmpty else { return }
    do {
      let validated = try model.core.validateExternalUrl(text, source: .pasted)
      if let url = NavigationPolicy.pageLink(validated.url) {
        tab.load(url)
      }
    } catch {
      model.send(.openSearch(SearchSession(anchor: .address, query: String(text.prefix(2048)), incognito: tab.isPrivate)))
    }
  }

  private func runLaunchScript() async {
    guard !launched else { return }
    launched = true
    let launch = BrowsingLaunch.current
    if let text = launch.pageURL, let validated = try? model.core.validateExternalUrl(text, source: .deepLinkUnsigned) {
      model.openPage(validated)
    }
    guard launch.findQuery != nil || launch.overlay != nil else { return }
    try? await Task.sleep(for: launch.delay)
    if let query = launch.findQuery { session.liveTab?.presentFind(query: query) }
    if let overlay = launch.overlay.flatMap(PageOverlayPreview.init(rawValue:)) { session.liveTab?.showOverlayPreview(overlay) }
  }
}

private struct DeckPose: ViewModifier {
  let transition: (any DeckTransition)?
  let screen: CGSize

  func body(content: Content) -> some View {
    if let transition, let pose = transition.pose, transition.phase != .idle, screen.width > 0 {
      let frame = pose.frame(at: transition.progress)
      content
        .clipShape(.rect(cornerRadius: pose.corner(at: transition.progress), style: .continuous))
        .scaleEffect(frame.width / screen.width, anchor: .topLeading)
        .offset(x: frame.minX, y: frame.minY)
    } else {
      content
    }
  }
}
#endif
