#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckHeaderRow: View {
  let deck: DeckModel

  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    GlassEffectContainer(spacing: GlassTokens.deckHeaderSpacing) {
      HStack(spacing: GlassTokens.deckHeaderSpacing) {
        if let group = deck.activeGroup {
          DeckGroupBackPill(name: group.name) {
            withAnimation(reduceMotion ? Motion.fade : .spring(response: 0.36, dampingFraction: 0.88)) {
              deck.closeGroup()
            }
          }
        } else {
          DeckSpaceSwitcher(deck: deck)
        }
        Spacer(minLength: Spacing.tight)
        if deck.snapshot.syncOn {
          DeckSyncedTabsButton(incognito: incognito)
        }
        DeckMoreMenu(incognito: incognito)
      }
    }
    .incognitoGlassScheme(incognito)
  }
}

private struct DeckGroupBackPill: View {
  let name: String
  let action: () -> Void

  @Environment(\.glassClarity) private var clarity

  var body: some View {
    Button(action: action) {
      HStack(spacing: 6) {
        Image(systemName: "chevron.left")
          .font(.system(size: TextRole.tiny.referenceSize, weight: .semibold))
          .foregroundStyle(SemanticColor.supporting.scheme.style)
        Text(name)
          .textRole(.label)
          .foregroundStyle(SemanticColor.text.scheme.style)
          .lineLimit(1)
      }
      .padding(.leading, Spacing.small)
      .padding(.trailing, Spacing.page)
      .frame(height: HitTarget.minimum)
      .contentShape(.capsule)
      .clarityGlass(clarity.glass.interactive(), clarity: clarity, in: .capsule)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .accessibilityLabel("Back to Tab Groups")
  }
}

struct DeckSpaceSwitcher: View {
  let deck: DeckModel

  @Environment(\.colorScheme) private var scheme
  @Environment(\.glassClarity) private var clarity
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Namespace private var glass

  var body: some View {
    content
      .animation(Motion.layout.animation(reduceMotion: reduceMotion), value: shownIndex)
      .animation(Motion.layout.animation(reduceMotion: reduceMotion), value: deck.side)
  }

  private static let glassID = "deckSpaceLabel"

  private var shownIndex: Int { deck.aimedSpaceIndex ?? deck.snapshot.currentSpaceIndex }

  private var shownSpace: DeckSpace? {
    deck.snapshot.spaces.indices.contains(shownIndex) ? deck.snapshot.spaces[shownIndex] : deck.snapshot.currentSpace
  }

  @ViewBuilder
  private var content: some View {
    let spaces = deck.snapshot.spaces
    if !deck.snapshot.syncOn || spaces.isEmpty {
      Color.clear
        .frame(width: 1, height: 1)
        .accessibilityElement()
        .accessibilityLabel(deck.side.isIncognito ? DeckCopy.incognito : DeckCopy.tabs)
        .accessibilityAddTraits(.isHeader)
    } else if spaces.count == 1 || deck.side.isIncognito {
      Label {
        Text(deck.side.isIncognito ? DeckCopy.incognito : spaces[0].name)
      } icon: {
        if !deck.side.isIncognito { DeckSpaceGlyph(space: spaces[0]) }
      }
      .textRole(.body)
      .labelStyle(.titleOnly)
      .padding(.leading, 14)
      .padding(.trailing, Spacing.page)
      .frame(height: HitTarget.minimum)
      .clarityGlass(clarity.glass, clarity: clarity, in: .capsule)
      .glassEffectID(Self.glassID, in: glass)
      .accessibilityAddTraits(.isHeader)
    } else {
      Menu {
        ForEach(spaces) { space in
          let selected = space.id == deck.snapshot.currentSpace?.id
          Button {
            withAnimation(reduceMotion ? Motion.fade : nil) { deck.slideToSpace(space, reduceMotion: reduceMotion) }
          } label: {
            Label(space.name, systemImage: selected ? "checkmark" : (space.symbol ?? "square.stack"))
          }
        }
      } label: {
        HStack(spacing: 6) {
          if let current = shownSpace, current.emoji != nil || current.symbol != nil {
            DeckSpaceGlyph(space: current)
              .textRole(.supporting)
              .foregroundStyle(SemanticColor.icon.scheme.style)
              .contentTransition(.symbolEffect(.replace))
          }
          Text(shownSpace?.name ?? "")
            .textRole(.body)
            .foregroundStyle(SemanticColor.text.scheme.style)
            .contentTransition(.numericText(value: Double(shownIndex)))
          Image(systemName: "chevron.down")
            .font(.system(size: TextRole.tiny.referenceSize, weight: .semibold))
            .foregroundStyle(SemanticColor.supporting.scheme.style)
        }
        .padding(.leading, 14)
        .padding(.trailing, Spacing.page)
        .frame(height: HitTarget.minimum)
        .contentShape(.capsule)
        .clarityGlass(clarity.glass.interactive(), clarity: clarity, in: .capsule)
        .glassEffectID(Self.glassID, in: glass)
      }
      .menuOrder(.fixed)
      .accessibilityLabel("Space, " + (shownSpace?.name ?? ""))
      .accessibilityHint("Shows your Mac’s spaces.")
    }
  }
}

struct DeckSpaceGlyph: View {
  let space: DeckSpace

  var body: some View {
    if let emoji = space.emoji {
      Text(emoji)
    } else {
      Image(systemName: space.symbol ?? "square.stack")
    }
  }
}

struct DeckMoreMenu: View {
  let incognito: Bool

  @Environment(AppModel.self) private var app

  var body: some View {
    Menu {
      Button("History", systemImage: "clock.arrow.circlepath") { app.send(.present(.library(.history))) }
      Button("Bookmarks", systemImage: "star") { app.send(.present(.library(.bookmarks))) }
      Button("Downloads", systemImage: "arrow.down.circle") { app.send(.present(.library(.downloads))) }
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
}

struct DeckSyncedTabsButton: View {
  let incognito: Bool

  @Environment(AppModel.self) private var app

  var body: some View {
    Button {
      app.present(.spaces, from: .spaces)
    } label: {
      DeckGlassCircle(size: HitTarget.minimum, incognito: incognito, tint: nil) {
        Image(systemName: "laptopcomputer")
          .fixedFont(.init(size: 16, weight: .medium))
          .dynamicTypeSize(.large)
          .foregroundStyle(SemanticColor.text.scheme.style)
          .presentationSource(.spaces)
      }
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .accessibilityLabel("Spaces")
    .accessibilityHint("Shows your Mac’s spaces.")
  }
}
#endif
