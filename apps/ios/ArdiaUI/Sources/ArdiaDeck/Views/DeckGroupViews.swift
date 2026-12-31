#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckGroupEditorAlert: ViewModifier {
  let deck: DeckModel

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var name = ""

  func body(content: Content) -> some View {
    content
      .asks {
        $0.alert(deck.groupEditor?.title ?? "", isPresented: shown, presenting: deck.groupEditor) { editor in
          TextField(TabGroupCopy.name, text: $name)
          Button(editor.confirm) {
            withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) { deck.commitGroupEditor(editor, name: name) }
          }
          Button(TabGroupCopy.cancel, role: .cancel) { deck.groupEditor = nil }
        }
      }
      .onChange(of: deck.groupEditor) { _, editor in
        if let editor { name = editor.initialName }
      }
  }

  private var shown: Binding<Bool> {
    Binding(
      get: { deck.groupEditor != nil },
      set: { if !$0 { deck.groupEditor = nil } }
    )
  }
}

struct DeckGroupMenuRow: View {
  let group: TabGroupEntry
  let onToggle: () -> Void
  let onRename: () -> Void
  let onUngroup: () -> Void

  var body: some View {
    let count = TabGroupCopy.tabCount(group.tabIDs.count)
    Menu {
      Button(
        group.isCollapsed ? TabGroupCopy.expand : TabGroupCopy.collapse,
        systemImage: group.isCollapsed ? "rectangle.expand.vertical" : "rectangle.compress.vertical",
        action: onToggle
      )
      Button(TabGroupCopy.rename, systemImage: "pencil", action: onRename)
      Button(TabGroupCopy.ungroup, systemImage: "rectangle.stack.badge.minus", action: onUngroup)
    } label: {
      Label("\(group.name) · \(count)", systemImage: "rectangle.stack")
    }
    .menuOrder(.fixed)
    .accessibilityLabel(group.name)
    .accessibilityValue(count)
  }
}

struct DeckGroupsView: View {
  let deck: DeckModel
  let geometry: DeckGeometry
  let thumbnails: TabThumbnails
  let morph: Namespace.ID?

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.glassClarity) private var clarity

  var body: some View {
    let groups = deck.filteredGroups
    let side = geometry.insets.sideInset(safeSide: geometry.safeSide)
    let top = geometry.safeTop + HitTarget.minimum + Spacing.page
    let bottom = geometry.insets.barTopFromBottom + Spacing.large
    if groups.isEmpty {
      VStack(spacing: Spacing.small) {
        Image(systemName: "rectangle.stack")
          .textRole(.display)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
          .accessibilityHidden(true)
        Text(deck.isSearching ? DeckCopy.noResults : "No Tab Groups")
          .textRole(.title)
          .foregroundStyle(SemanticColor.text.scheme.style)
        Text(deck.isSearching ? DeckCopy.noResultsMessage(deck.query) : "Group tabs from a card’s menu or tidy them by site.")
          .textRole(.supporting)
          .foregroundStyle(SemanticColor.supporting.scheme.style)
          .multilineTextAlignment(.center)
          .frame(maxWidth: 260)
        if !deck.isSearching, deck.snapshot.tabs(on: .normal).count > 1 {
          Button {
            withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) { deck.tidy() }
          } label: {
            Label(TabGroupCopy.tidyTabs, systemImage: "sparkles")
              .textRole(.label)
              .foregroundStyle(SemanticColor.text.scheme.style)
              .padding(.horizontal, Spacing.page)
              .frame(height: HitTarget.minimum)
              .clarityGlass(clarity.glass.interactive(), clarity: clarity, in: .capsule)
          }
          .buttonStyle(.ardiaGlyphOnGlass)
          .padding(.top, Spacing.tight)
        }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .padding(.horizontal, side)
      .padding(.bottom, bottom - top)
    } else {
      let tabsByID = Dictionary(deck.snapshot.tabs(on: .normal).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
      let grid = DeckGridLayout(geometry: geometry)
      let rows = stride(from: 0, to: groups.count, by: grid.columns).map { start in
        Array(groups[start ..< min(start + grid.columns, groups.count)])
      }
      ScrollView {
        VStack(alignment: .leading, spacing: Spacing.medium) {
          ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
            HStack(alignment: .top, spacing: DeckGridLayout.columnSpacing) {
              ForEach(row) { group in
                let members = group.tabIDs.compactMap { tabsByID[$0] }
                DeckGroupCard(
                  group: group,
                  tabs: members,
                  cardWidth: grid.columnWidth,
                  cardHeight: grid.faceHeight,
                  corner: grid.corner,
                  thumbnails: thumbnails,
                  morph: morph,
                  onOpen: {
                    withAnimation(reduceMotion ? Motion.fade : .spring(response: 0.36, dampingFraction: 0.88)) {
                      deck.openGroup(group.id)
                    }
                  },
                  onRename: { deck.requestRename(group) },
                  onUngroup: {
                    withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) {
                      deck.ungroupTabGroup(id: group.id)
                    }
                  },
                  onCloseAll: {
                    withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) {
                      deck.closeTabGroup(group)
                    }
                  }
                )
              }
              ForEach(row.count ..< grid.columns, id: \.self) { _ in
                Color.clear
                  .frame(width: grid.columnWidth, height: 1)
                  .accessibilityHidden(true)
              }
            }
          }
        }
        .padding(.horizontal, grid.side)
        .padding(.top, top)
        .padding(.bottom, bottom)
      }
      .scrollIndicators(.hidden)
      .scrollClipDisabled()
    }
  }
}

private struct DeckGroupCard: View {
  let group: TabGroupEntry
  let tabs: [DeckTab]
  let cardWidth: CGFloat
  let cardHeight: CGFloat
  let corner: CGFloat
  let thumbnails: TabThumbnails
  let morph: Namespace.ID?
  let onOpen: () -> Void
  let onRename: () -> Void
  let onUngroup: () -> Void
  let onCloseAll: () -> Void

  @Environment(\.displayScale) private var displayScale

  private static let maxStacked = 3
  private static let peekStep: CGFloat = 12
  private static let stackLead: CGFloat = 24

  var body: some View {
    let stacked = Array(tabs.suffix(Self.maxStacked))
    let count = stacked.count
    let faceWidth = max(cardWidth - Self.stackLead, 80)
    let faceHeight = cardHeight * (faceWidth / max(cardWidth, 1))
    let cardCorner = corner * (faceWidth / max(cardWidth, 1))
    let totalLead = CGFloat(max(count - 1, 0)) * Self.peekStep
    let centerShift = (Self.stackLead - totalLead) / 2
    Button(action: onOpen) {
      VStack(alignment: .leading, spacing: Spacing.tight) {
        ZStack(alignment: .trailing) {
          ForEach(Array(stacked.enumerated()), id: \.element.id) { index, tab in
            let depth = count - 1 - index
            let scale = 1 - CGFloat(depth) * 0.06
            let scaledWidth = faceWidth * scale
            let scaledHeight = faceHeight * scale
            let scaledCorner = cardCorner * scale
            let scaledShape = RoundedRectangle(cornerRadius: scaledCorner, style: .continuous)
            let trailing = CGFloat(depth) * Self.peekStep + centerShift + (faceWidth - scaledWidth)
            DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(cardWidth * displayScale))
              .frame(maxWidth: .infinity, maxHeight: .infinity)
              .clipShape(scaledShape)
              .overlay(scaledShape.strokeBorder(SemanticColor.text.color.opacity(0.08), lineWidth: 0.5))
              .overlay {
                if depth > 0 {
                  scaledShape
                    .fill(Color.black.opacity(Double(depth) * 0.07))
                    .allowsHitTesting(false)
                }
              }
              .shadow(color: Color.black.opacity(depth == 0 ? 0.14 : 0.08), radius: depth == 0 ? 12 : 6, y: 4)
              .modifier(DeckMorph(id: tab.id, namespace: morph))
              .frame(width: scaledWidth, height: scaledHeight)
              .padding(.trailing, trailing)
              .zIndex(Double(index))
          }
        }
        .frame(width: cardWidth, height: faceHeight, alignment: .trailing)
        VStack(alignment: .leading, spacing: Spacing.micro) {
          Text(group.name)
            .textRole(.label)
            .foregroundStyle(SemanticColor.text.scheme.style)
            .lineLimit(1)
          Text(TabGroupCopy.tabCount(group.tabIDs.count))
            .textRole(.caption)
            .foregroundStyle(SemanticColor.supporting.scheme.style)
            .lineLimit(1)
        }
        .padding(.horizontal, Spacing.hairline)
      }
      .contentShape(.rect(cornerRadius: cardCorner, style: .continuous))
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .contextMenu {
      Button(TabGroupCopy.rename, systemImage: "pencil", action: onRename)
      Button(TabGroupCopy.ungroup, systemImage: "rectangle.stack.badge.minus", action: onUngroup)
      Divider()
      Button("Close All Tabs", systemImage: "xmark", role: .destructive, action: onCloseAll)
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(group.name)
    .accessibilityValue(TabGroupCopy.tabCount(group.tabIDs.count))
    .accessibilityAddTraits(.isButton)
  }
}
#endif
