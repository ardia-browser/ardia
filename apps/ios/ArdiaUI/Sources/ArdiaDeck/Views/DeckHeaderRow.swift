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
          Color.clear
            .frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(incognito ? DeckCopy.incognito : DeckCopy.tabs)
            .accessibilityAddTraits(.isHeader)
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
    .accessibilityLabel("Back to Tab Groups, \(name)")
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
