#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckSurface: View {
  let deck: DeckModel
  let transition: DeckPullTransition
  let thumbnails: TabThumbnails
  let geometry: DeckGeometry
  let driver: DeckStackDriver
  let openingTab: DeckTab?
  let onOpen: (DeckTab, CGRect) -> Void
  let onClose: (DeckTab) -> Void
  let onIncognito: () -> Void
  let onNewTab: (Bool) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.colorScheme) private var scheme
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    let incognito = deck.side.isIncognito
    let shift = CGFloat(deck.spaceShift.value)
    let chrome = chromeOpacity
    ZStack {
      backdrop(incognito: incognito, shift: shift)
      cards(shift: shift)
      if deck.tabs.isEmpty {
        DeckEmptyState(side: deck.side, query: deck.query)
          .position(x: geometry.width / 2 + shift, y: geometry.cardCenterY - 64)
          .allowsHitTesting(false)
      }
      if let tab = openingTab, let pose = transition.pose {
        DeckOpeningCard(tab: tab, pose: pose, progress: transition.progress, thumbnails: thumbnails)
      }
      DeckChrome(
        deck: deck,
        geometry: geometry,
        onIncognito: onIncognito,
        onNewTab: onNewTab
      )
      .opacity(chrome)
      .allowsHitTesting(chrome > 0.99)
      .accessibilityHidden(chrome < 0.99)
    }
    .environment(\.colorScheme, incognito ? .dark : scheme)
    .frame(width: geometry.width, height: geometry.height)
  }

  private var chromeOpacity: CGFloat {
    switch transition.phase {
    case .idle: 1
    case .pulling, .landingInDeck, .returningToPage, .openingCard:
      transition.progress >= 0.999 ? 1 : min(max((transition.progress - 0.6) / 0.4, 0), 1)
    }
  }

  private var hiddenID: String? {
    switch transition.phase {
    case .pulling(let id), .landingInDeck(let id), .returningToPage(let id): id
    case .idle, .openingCard: nil
    }
  }

  @ViewBuilder
  private func backdrop(incognito: Bool, shift: CGFloat) -> some View {
    ZStack {
      DeckBackdrop(look: app.spaceLook, incognito: false)
      if let neighbour = neighbourIndex(shift: shift) {
        DeckBackdrop(look: deck.snapshot.spaces[neighbour].look, incognito: false)
          .opacity(SpacePaging.revealed(shift: shift, width: geometry.width))
      }
      DeckBackdrop(look: app.spaceLook, incognito: true)
        .opacity(incognito ? 1 : 0)
    }
  }

  private func neighbourIndex(shift: CGFloat) -> Int? {
    guard deck.isSpacePaging, shift != 0 else { return nil }
    let index = deck.snapshot.currentSpaceIndex + (shift < 0 ? 1 : -1)
    return deck.snapshot.spaces.indices.contains(index) ? index : nil
  }

  @ViewBuilder
  private func cards(shift: CGFloat) -> some View {
    ZStack {
      Group {
        switch deck.layout {
        case .stack:
          DeckStackView(
            deck: deck,
            geometry: geometry,
            thumbnails: thumbnails,
            hiddenID: hiddenID,
            openingID: openingTab?.id,
            openingProgress: transition.progress,
            onOpen: onOpen,
            onClose: onClose
          )
          .contentShape(.rect)
          .onTapGesture(coordinateSpace: .local) { location in tap(at: location) }
          .gesture(
            DeckPanGesture(
              shouldBegin: { point in driver.shouldBegin(at: point, deck: deck, geometry: geometry) },
              onEvent: { event in driver.handle(event, deck: deck, geometry: geometry, reduceMotion: reduceMotion) }
            )
          )
        case .grid:
          DeckGridView(
            deck: deck,
            geometry: geometry,
            thumbnails: thumbnails,
            openingID: openingTab?.id,
            onOpen: onOpen,
            onClose: onClose
          )
        }
      }
      .offset(x: shift)
      if let neighbour = neighbourIndex(shift: shift) {
        DeckNeighbourPeek(
          tabs: Array(deck.tabs(inSpaceAt: neighbour).suffix(SpacePaging.neighbourCards)),
          geometry: geometry,
          thumbnails: thumbnails
        )
        .offset(x: shift + (shift < 0 ? geometry.width : -geometry.width))
        .allowsHitTesting(false)
      }
    }
  }

  private func tap(at location: CGPoint) {
    let scroll = CGFloat(deck.scroll.value)
    let tabs = deck.tabs
    for index in stride(from: tabs.count - 1, through: 0, by: -1) {
      let relative = CGFloat(index) - scroll
      if geometry.closeHit(relative, isLast: index == tabs.count - 1, at: location), index == deck.focusedIndex {
        onClose(tabs[index])
        return
      }
    }
    guard let index = geometry.cardIndex(at: location, count: tabs.count, scroll: scroll) else { return }
    onOpen(tabs[index], geometry.cardFrame(CGFloat(index) - scroll))
  }
}

struct DeckNeighbourPeek: View {
  let tabs: [DeckTab]
  let geometry: DeckGeometry
  let thumbnails: TabThumbnails

  var body: some View {
    let scroll = DeckGeometry.initialScroll(count: tabs.count)
    ZStack(alignment: .topLeading) {
      Color.clear
      ForEach(Array(tabs.enumerated()), id: \.element.id) { index, tab in
        let frame = geometry.cardFrame(CGFloat(index) - scroll)
        DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(geometry.cardWidth * 3))
          .frame(width: geometry.cardWidth, height: geometry.cardHeight)
          .clipShape(RoundedRectangle(cornerRadius: geometry.cardCorner, style: .continuous))
          .scaleEffect(geometry.pileScale(CGFloat(index) - scroll))
          .shadow(color: .black.opacity(0.16), radius: 18, x: -2, y: 4)
          .position(x: frame.midX, y: frame.midY)
          .zIndex(Double(index))
      }
    }
    .frame(width: geometry.width, height: geometry.height)
    .overlay {
      if tabs.isEmpty {
        DeckEmptyState(side: .normal, query: "")
          .position(x: geometry.width / 2, y: geometry.cardCenterY - 64)
      }
    }
    .accessibilityHidden(true)
  }
}

struct DeckOpeningCard: View {
  let tab: DeckTab
  let pose: DeckTransitionPose
  let progress: CGFloat
  let thumbnails: TabThumbnails

  var body: some View {
    let frame = pose.frame(at: progress)
    DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(pose.pageFrame.width * 3))
      .frame(width: frame.width, height: frame.height)
      .clipShape(RoundedRectangle(cornerRadius: pose.corner(at: progress), style: .continuous))
      .shadow(color: .black.opacity(0.16 * Double(progress)), radius: 18, x: -2, y: 4)
      .position(x: frame.midX, y: frame.midY)
      .allowsHitTesting(false)
      .accessibilityHidden(true)
  }
}
#endif
