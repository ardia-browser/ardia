#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

struct PageMenuSheet: View {
  let source: any PageMenuSource
  let standaloneSite: Bool
  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var showingSite: Bool
  @State private var menuHeight: CGFloat? = PageMenuHeight.last
  @State private var siteHeight: CGFloat? = PageMenuHeight.site
  @State private var detent: PresentationDetent
  @State private var pending: PageMenuAction?
  @State private var feedback: String?
  @State private var feedbackTask: Task<Void, Never>?
  @State private var confirmingTranslate = false
  @State private var heldBlockers: Bool?

  init(source: any PageMenuSource, startsOnSite: Bool = false, standaloneSite: Bool = false) {
    self.source = source
    self.standaloneSite = standaloneSite
    _showingSite = State(initialValue: startsOnSite)
    let initial = startsOnSite ? (PageMenuHeight.site ?? PageMenuHeight.last) : PageMenuHeight.last
    _detent = State(initialValue: initial.map(PresentationDetent.height) ?? .medium)
  }

  var body: some View {
    content
      .presentationDetents(detents, selection: $detent)
      .presentationDragIndicator(.hidden)
      .onChange(of: activeHeight) { _, new in
        guard let new else { return }
        withAnimation(Motion.handoff.animation(reduceMotion: reduceMotion)) {
          detent = .height(new)
        }
      }
      .onChange(of: showingSite) { _, _ in
        guard let target = activeHeight else { return }
        withAnimation(Motion.handoff.animation(reduceMotion: reduceMotion)) {
          detent = .height(target)
        }
      }
      .confirmationDialog(String(localized: "Translate with Google?"), isPresented: $confirmingTranslate, titleVisibility: .visible) {
        Button(String(localized: "Translate")) { run(.translate) }
      } message: {
        Text("Google will see this page’s address.")
      }
      .onDisappear {
        feedbackTask?.cancel()
        if let pending { source.perform(pending) }
      }
  }

  private var activeHeight: CGFloat? {
    showingSite ? (siteHeight ?? menuHeight) : menuHeight
  }

  private var detents: Set<PresentationDetent> {
    var set: Set<PresentationDetent> = []
    if let menuHeight { set.insert(.height(menuHeight)) }
    if let siteHeight { set.insert(.height(siteHeight)) }
    if set.isEmpty { set.insert(.medium) }
    return set
  }

  @ViewBuilder
  private var content: some View {
    if let facts = source.facts {
      let current = shown(facts)
      ScrollView {
        ZStack {
          if showingSite {
            SiteSettingsPage(
              facts: current,
              onBack: standaloneSite ? nil : { setShowingSite(false) },
              onClose: { model.send(.dismissSheet) },
              perform: run
            )
            .padding(PageMenuLayout.padding)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { measured in
              record(measured, into: &siteHeight, cache: { PageMenuHeight.site = $0 })
            }
            .transition(pageTransition)
          } else {
            menu(current)
              .padding(PageMenuLayout.padding)
              .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { measured in
                record(measured, into: &menuHeight, cache: { PageMenuHeight.last = $0 })
              }
              .transition(pageTransition)
          }
        }
      }
      .scrollBounceBehavior(.basedOnSize)
      .background(Color(.systemGroupedBackground))
      .ignoresSafeArea(edges: .bottom)
    } else {
      ContentUnavailableView(String(localized: "No Page"), systemImage: "safari")
        .background(Color(.systemGroupedBackground))
    }
  }

  private var pageTransition: AnyTransition {
    reduceMotion
      ? .opacity
      : .opacity.combined(with: .scale(scale: 0.98, anchor: .bottom))
  }

  private func setShowingSite(_ show: Bool) {
    withAnimation(Motion.handoff.animation(reduceMotion: reduceMotion)) {
      showingSite = show
    }
  }

  private func record(_ measured: CGFloat, into target: inout CGFloat?, cache: (CGFloat) -> Void) {
    let rounded = (measured - Self.windowBottomInset()).rounded(.up)
    guard rounded > 0 else { return }
    cache(rounded)
    if target.map({ abs($0 - rounded) > 1 }) ?? true { target = rounded }
  }

  private func shown(_ facts: PageMenuFacts) -> PageMenuFacts {
    var facts = facts
    if let heldBlockers { facts.blockersOn = heldBlockers }
    return facts
  }

  private func menu(_ facts: PageMenuFacts) -> some View {
    let groups = PageMenuLayout.groups(for: facts)
    return VStack(spacing: PageMenuLayout.spacing) {
      NavCapsule(facts: facts, feedback: feedback, run: run)
      PageMenuTiles(isEnabled: facts.isWebPage, isPrivate: facts.isPrivate, run: tile)
      ForEach(Array(groups.enumerated()), id: \.offset) { index, rows in
        MenuGroup(rows: rows, isLast: index == groups.count - 1, run: run, confirmTranslate: { translate(facts) }, openSite: { setShowingSite(true) })
      }
    }
  }

  static func windowBottomInset() -> CGFloat {
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    return scene?.keyWindow?.safeAreaInsets.bottom ?? 0
  }

  private func tile(_ tile: PageMenuTile) {
    switch tile {
    case .reader: run(.reader)
    case .find: run(.find)
    case .share: run(.share)
    case .copyLink:
      run(.copyLink)
      show(PageMenuLayout.copiedFeedback)
    }
  }

  private func run(_ action: PageMenuAction) {
    if case .setBlockers(let on) = action { heldBlockers = on }
    if case .togglePin = action, let facts = source.facts {
      if PageMenuLayout.pinNeedsSync(facts) {
        source.perform(action)
        model.send(.dismissSheet)
        return
      }
      show(PageMenuLayout.pinFeedback(wasPinned: PageMenuLayout.isPinned(facts)))
    }
    guard PageMenuLayout.closesMenu(action) else {
      source.perform(action)
      return
    }
    if PageMenuLayout.runsAfterDismissal(action) {
      pending = action
    } else {
      source.perform(action)
    }
    model.send(.dismissSheet)
  }

  private func translate(_ facts: PageMenuFacts) {
    if facts.translateAsks {
      confirmingTranslate = true
    } else {
      run(.translate)
    }
  }

  private func show(_ text: String) {
    feedbackTask?.cancel()
    withAnimation(Motion.fade) { feedback = text }
    feedbackTask = Task {
      try? await Task.sleep(for: PageMenuLayout.feedbackDuration)
      guard !Task.isCancelled else { return }
      withAnimation(Motion.fade) { feedback = nil }
    }
  }
}
#endif
