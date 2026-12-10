#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckStackView: View {
  let deck: DeckModel
  let geometry: DeckGeometry
  let thumbnails: TabThumbnails
  let hiddenID: String?
  let openingID: String?
  let openingProgress: CGFloat
  let onOpen: (DeckTab, CGRect) -> Void
  let onClose: (DeckTab) -> Void

  @Environment(AppModel.self) private var app

  var body: some View {
    let tabs = deck.tabs
    let scroll = CGFloat(deck.scroll.value)
    let range = geometry.mountedRange(scroll: scroll, count: tabs.count)
    let lift = deck.lifted
    let openingIndex = openingID.flatMap { id in tabs.firstIndex { $0.id == id } }
    ZStack(alignment: .topLeading) {
      Color.clear
      ForEach(range, id: \.self) { index in
        let tab = tabs[index]
        let relative = CGFloat(index) - scroll
        let offset = lift?.id == tab.id ? lift?.offset ?? 0 : 0
        let slide = openingIndex.map { index > $0 ? (1 - openingProgress) * geometry.width : 0 } ?? 0
        let frame = geometry.cardFrame(relative, lift: offset).offsetBy(dx: slide, dy: 0)
        let headerFade = openingID == nil ? 1 : min(max((openingProgress - 0.7) / 0.3, 0), 1)
        DeckCardView(
          tab: tab,
          placement: DeckCardPlacement(
            frame: frame,
            scale: geometry.pileScale(relative),
            header: geometry.header(relative, isLast: index == tabs.count - 1),
            headerOpacity: DeckHeaderLayout.liftFade(offset) * headerFade,
            zIndex: Double(index)
          ),
          size: CGSize(width: geometry.cardWidth, height: geometry.cardHeight),
          corner: geometry.cardCorner,
          isSelected: tab.id == deck.snapshot.selectedId,
          isHidden: tab.id == hiddenID || tab.id == openingID,
          thumbnails: thumbnails,
          snapshot: deck.snapshot,
          onClose: { onClose(tab) },
          onCopy: { copy(tab) },
          onPin: { pin(tab) },
          onMove: { space in move(tab, to: space) }
        )
        .id(tab.id)
      }
      if let flying = deck.flying {
        let offset = CGFloat(deck.liftOffset.value)
        DeckCardView(
          tab: flying.tab,
          placement: DeckCardPlacement(
            frame: geometry.cardFrame(flying.relative, lift: offset),
            scale: geometry.pileScale(flying.relative),
            header: geometry.header(flying.relative, isLast: false),
            headerOpacity: DeckHeaderLayout.liftFade(offset),
            zIndex: Double(tabs.count + 1)
          ),
          size: CGSize(width: geometry.cardWidth, height: geometry.cardHeight),
          corner: geometry.cardCorner,
          isSelected: false,
          isHidden: false,
          thumbnails: thumbnails,
          snapshot: deck.snapshot,
          onClose: {},
          onCopy: {},
          onPin: {},
          onMove: { _ in }
        )
        .id("flying-" + flying.tab.id)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
      }
    }
    .frame(width: geometry.width, height: geometry.height)
    .accessibilityElement(children: .contain)
    .accessibilityScrollAction { edge in scrollOne(edge) }
  }

  private func copy(_ tab: DeckTab) {
    DeckPasteboard.copy(tab.url, isPrivate: tab.isPrivate)
    app.toasts.show(.copiedLink())
  }

  private func pin(_ tab: DeckTab) {
    if let source = deck.source as? ShellDeckSource {
      source.setPinned(tab.id, !tab.isPinned)
      deck.refresh()
    }
  }

  private func move(_ tab: DeckTab, to space: DeckSpace) {
    withAnimation(Motion.layout.animation) { deck.moveToSpace(tab, to: space) }
  }

  private func scrollOne(_ edge: Edge) {
    let target = deck.focusedIndex + (edge == .trailing ? 1 : -1)
    guard deck.tabs.indices.contains(target) else { return }
    deck.scroll.animate(to: Double(target), token: Motion.layout)
  }
}
#endif
