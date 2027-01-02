#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckHeaderRow: View {
  let deck: DeckModel
  let onIncognito: () -> Void

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    GlassEffectContainer(spacing: GlassTokens.deckHeaderSpacing) {
      HStack(spacing: GlassTokens.deckHeaderSpacing) {
        Color.clear
          .frame(width: 1, height: 1)
          .accessibilityElement()
          .accessibilityLabel(incognito ? DeckCopy.incognito : DeckCopy.tabs)
          .accessibilityAddTraits(.isHeader)
        Spacer(minLength: Spacing.tight)
        if deck.snapshot.syncOn {
          DeckIncognitoSwitch(deck: deck, size: HitTarget.minimum, action: onIncognito)
        }
        DeckMoreMenu(deck: deck)
      }
    }
    .incognitoGlassScheme(incognito)
  }
}

struct DeckMoreMenu: View {
  let deck: DeckModel

  @Environment(AppModel.self) private var app
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    Menu {
      tabActions
      Divider()
      Menu("Library", systemImage: "books.vertical") {
        Button("Archive", systemImage: "archivebox") { app.send(.present(.archive)) }
        Button("History", systemImage: "clock.arrow.circlepath") { app.send(.present(.library(.history))) }
        Button("Bookmarks", systemImage: "star") { app.send(.present(.library(.bookmarks))) }
        Button("Downloads", systemImage: "arrow.down.circle") { app.send(.present(.library(.downloads))) }
      }
      .menuOrder(.fixed)
      Button("Settings", systemImage: "gearshape") { app.send(.present(.settings(page: nil))) }
    } label: {
      DeckGlassCircle(size: HitTarget.minimum, incognito: incognito, tint: nil) {
        Image(systemName: "ellipsis")
          .fixedFont(.init(size: 16, weight: .medium))
          .dynamicTypeSize(.large)
          .foregroundStyle(SemanticColor.text.scheme.style)
      }
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .menuIndicator(.hidden)
    .menuOrder(.fixed)
    .tint(SemanticColor.text.color)
    .roundMenuPreview()
    .accessibilityLabel("More")
  }

  @ViewBuilder
  private var tabActions: some View {
    let animation = Motion.layout.animation(reduceMotion: reduceMotion)
    if deck.sideTabCount > 1 {
      SortTabsMenu { key in withAnimation(animation) { deck.sort(by: key) } }
      Button(TabGroupCopy.tidyTabs, systemImage: "sparkles") { withAnimation(animation) { deck.tidy() } }
        .accessibilityHint(TabGroupCopy.tidyHint)
    }
    if !deck.groups.isEmpty {
      Menu(TabGroupCopy.tabGroups, systemImage: "square.stack") { DeckGroupMenuRows(deck: deck) }
    }
    if !incognito {
      if deck.duplicateCount > 0 {
        Button(TabCleanupCopy.closeDuplicates(deck.duplicateCount), systemImage: "square.on.square") {
          withAnimation(animation) { deck.closeDuplicates() }
        }
      }
      DeckClosedTabsMenu(deck: deck, symbol: "arrow.uturn.backward")
    }
  }
}

struct DeckIncognitoSwitch: View {
  let deck: DeckModel
  let size: CGFloat
  var handedOff = false
  let action: () -> Void
  @Environment(\.glassClarity) private var clarity

  var body: some View {
    let on = deck.side.isIncognito
    Button(action: action) {
      IncognitoEyes(size: IncognitoEyes.Size.control)
        .foregroundStyle(SemanticColor.text.scheme.style)
        .handedOff(handedOff)
        .frame(width: size, height: size)
        .contentShape(.circle)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .materializedGlass(true, GlassTokens.glass(clarity: clarity, interactive: true, tint: nil, incognito: on), in: .circle, handedOff: handedOff, clarity: clarity)
    .incognitoGlassScheme(on)
    .contextMenu {
      if deck.hasIncognitoTabs {
        Button("Close Incognito Tabs", systemImage: "xmark", role: .destructive) { deck.requestCloseIncognito() }
      }
    }
    .roundMenuPreview()
    .accessibilityLabel(DeckCopy.incognito)
    .accessibilityHint(on ? "Shows your tabs." : "Shows your Incognito tabs.")
    .accessibilityAddTraits(on ? [.isToggle, .isSelected] : .isToggle)
    .accessibilityAction(named: "Close Incognito Tabs") { deck.requestCloseIncognito() }
  }
}
#endif
