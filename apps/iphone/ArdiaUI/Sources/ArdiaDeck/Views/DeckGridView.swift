#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UniformTypeIdentifiers

struct DeckGridView: View {
  let deck: DeckModel
  let geometry: DeckGeometry
  let thumbnails: TabThumbnails
  let openingID: String?
  let onOpen: (DeckTab, CGRect) -> Void
  let onClose: (DeckTab) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var dragging: String?
  @State private var position = ScrollPosition(idType: String.self)

  var body: some View {
    let layout = DeckGridLayout(geometry: geometry)
    let columns = Array(repeating: GridItem(.fixed(layout.columnWidth), spacing: DeckGridLayout.columnSpacing, alignment: .top), count: layout.columns)
    ScrollView(.vertical) {
      LazyVGrid(columns: columns, spacing: DeckGridLayout.rowSpacing) {
        ForEach(deck.tabs) { tab in
          DeckGridTile(
            tab: tab,
            layout: layout,
            isSelected: tab.id == deck.snapshot.selectedId,
            isHidden: tab.id == openingID || tab.id == dragging,
            thumbnails: thumbnails,
            snapshot: deck.snapshot,
            onOpen: { frame in onOpen(tab, frame) },
            onClose: { onClose(tab) },
            onMove: { space in withAnimation(reflow) { deck.moveToSpace(tab, to: space) } }
          )
          .onDrag {
            dragging = tab.id
            return provider(for: tab)
          } preview: {
            DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(layout.columnWidth * 3))
              .frame(width: layout.columnWidth, height: layout.faceHeight)
              .clipShape(RoundedRectangle(cornerRadius: layout.corner, style: .continuous))
          }
          .onDrop(of: [.url, .plainText], delegate: DeckGridDrop(target: tab.id, deck: deck, dragging: $dragging, haptics: app.haptics, reflow: reflow))
        }
      }
      .padding(.horizontal, layout.side)
      .padding(.top, DeckGridLayout.topPadding)
      .scrollTargetLayout()
    }
    .scrollPosition($position, anchor: .center)
    .contentMargins(.top, layout.top, for: .scrollContent)
    .contentMargins(.bottom, layout.bottom, for: .scrollContent)
    .scrollIndicators(.hidden)
    .scrollDismissesKeyboard(.immediately)
    .mask(
      VStack(spacing: 0) {
        LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom)
          .frame(height: layout.top)
        Rectangle()
      }
    )
    .onAppear {
      if let selected = deck.snapshot.selectedId, deck.tabs.contains(where: { $0.id == selected }) {
        position.scrollTo(id: selected, anchor: .center)
      }
    }
    .onChange(of: deck.query) { _, _ in
      if let last = deck.tabs.last { position.scrollTo(id: last.id) }
    }
  }

  private var reflow: Animation { Motion.animation(Motion.gridReflow, reduceMotion: reduceMotion) }

  private func provider(for tab: DeckTab) -> NSItemProvider {
    let provider = NSItemProvider()
    if let url = tab.webURL {
      provider.registerObject(url as NSURL, visibility: .all)
    }
    provider.registerObject(DeckGridDrop.marker + tab.id as NSString, visibility: .ownProcess)
    return provider
  }
}

struct DeckGridDrop: DropDelegate {
  static let marker = "ardia-tab:"

  let target: String
  let deck: DeckModel
  @Binding var dragging: String?
  let haptics: Haptics
  let reflow: Animation

  func validateDrop(info: DropInfo) -> Bool {
    dragging != nil && !deck.isSearching && deck.side == .normal
  }

  func dropEntered(info: DropInfo) {
    guard let dragging, dragging != target, !deck.isSearching, deck.side == .normal else { return }
    let ids = deck.tabs.map(\.id)
    guard let from = ids.firstIndex(of: dragging), let to = ids.firstIndex(of: target) else { return }
    let before: String? = to > from ? (ids.indices.contains(to + 1) ? ids[to + 1] : nil) : target
    withAnimation(reflow) { _ = deck.move(dragging, before: before) }
    haptics.play(.detent)
  }

  func dropUpdated(info: DropInfo) -> DropProposal? {
    DropProposal(operation: .move)
  }

  func performDrop(info: DropInfo) -> Bool {
    dragging = nil
    haptics.play(.land)
    return true
  }
}
#endif
