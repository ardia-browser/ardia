#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckBottomBar: View {
  let deck: DeckModel
  let gap: CGFloat
  let onIncognito: () -> Void
  let onNewTab: (Bool) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.searchMorphNamespace) private var morph

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    GlassEffectContainer(spacing: gap) {
      HStack(spacing: gap) {
        if deck.snapshot.syncOn {
          Button {
            app.present(.spaces, from: .spaces)
          } label: {
            DeckGlassCircle(size: BarInsets.control, incognito: incognito, tint: nil) {
              Image(systemName: "laptopcomputer")
                .font(.system(size: 18, weight: .medium))
                .foregroundStyle(.primary)
                .frame(width: BarInsets.control, height: BarInsets.control)
                .presentationSource(.spaces)
            }
          }
          .buttonStyle(.ardiaGlyphOnGlass)
          .accessibilityLabel("Spaces")
          .accessibilityHint("Shows your Mac’s spaces.")
        } else {
          DeckIncognitoSwitch(deck: deck, size: BarInsets.control, action: onIncognito)
        }
        DeckSearchField(deck: deck)
        DeckPlusButton(deck: deck, onNewTab: onNewTab)
      }
    }
    .incognitoGlassScheme(incognito)
  }
}

struct DeckSearchField: View {
  let deck: DeckModel

  @State private var text = ""
  @FocusState private var focused: Bool
  @Environment(\.glassClarity) private var clarity

  var body: some View {
    HStack(spacing: Spacing.tight) {
      Image(systemName: "magnifyingglass")
        .font(.system(size: 14, weight: .medium))
        .foregroundStyle(.primary)
        .accessibilityHidden(true)
      TextField(DeckCopy.searchTabs, text: $text)
        .font(.callout)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .submitLabel(.search)
        .focused($focused)
        .onSubmit { focused = false }
      if !text.isEmpty {
        Button {
          text = ""
        } label: {
          Image(systemName: "xmark.circle.fill")
            .foregroundStyle(.primary)
            .frame(width: HitTarget.minimum, height: HitTarget.minimum)
            .contentShape(.rect)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .accessibilityLabel("Clear Text")
      }
    }
    .padding(.leading, Spacing.page)
    .padding(.trailing, text.isEmpty ? Spacing.page : 2)
    .frame(maxWidth: .infinity, minHeight: BarInsets.control, maxHeight: BarInsets.control)
    .clarityGlass(clarity.glass.interactive(), clarity: clarity, in: .capsule)
    .onChange(of: text) { _, query in deck.setQuery(query) }
    .onChange(of: deck.side) { _, _ in text = "" }
  }
}

struct DeckPlusButton: View {
  let deck: DeckModel
  let onNewTab: (Bool) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.searchMorphNamespace) private var morph
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.glassClarity) private var clarity

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    Button {
      app.tapPlus { onNewTab(incognito) }
    } label: {
      Image(systemName: "plus")
        .font(.system(size: 18, weight: .medium))
        .foregroundStyle(.primary)
        .handedOff(app.shell.search?.anchor == .deckPlus)
        .frame(width: BarInsets.control, height: BarInsets.control)
        .contentShape(.circle)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .materializedGlass(
      true,
      GlassTokens.glass(clarity: clarity, interactive: true, tint: SpaceInk.glassTint(for: app.spaceLook, incognito: incognito), incognito: incognito),
      in: .circle,
      handedOff: app.shell.search?.anchor == .deckPlus,
      clarity: clarity
    )
    .modifier(MorphID(id: SearchAnchorID.deckPlus.rawValue, namespace: morph))
    .searchAnchor(.deckPlus, shape: .circle, glyph: .symbol("plus"), tint: SpaceInk.glassTint(for: app.spaceLook, incognito: incognito))
    .plusMenu(menuSections, anchor: .deckPlus, voice: app.plusVoice(anchor: .deckPlus, incognito: incognito))
    .roundMenuPreview()
    .accessibilityLabel("New Tab")
    .confirmationDialog(
      deck.confirmation?.title ?? "",
      isPresented: confirmationShown,
      titleVisibility: .visible,
      presenting: deck.confirmation
    ) { confirmation in
      Button(confirmation.button, role: .destructive) {
        withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) { deck.confirm(confirmation) }
      }
      Button("Cancel", role: .cancel) {}
    } message: { confirmation in
      if let message = confirmation.message { Text(message) }
    }
  }

  private var confirmationShown: Binding<Bool> {
    Binding(
      get: { deck.confirmation != nil },
      set: { if !$0 { deck.confirmation = nil } }
    )
  }

  private var menuSections: [[PlusMenuItem]] {
    let animation = Motion.layout.animation(reduceMotion: reduceMotion)
    var opening: [PlusMenuItem] = []
    if incognito {
      opening.append(PlusMenuItem(String(localized: "New Tab"), systemImage: "plus") { onNewTab(false) })
    }
    opening.append(PlusMenuItem(String(localized: "New Incognito Tab"), systemImage: "eyes") { onNewTab(true) })
    if deck.snapshot.canReopen {
      opening.append(PlusMenuItem(String(localized: "Reopen Last Closed Tab"), systemImage: "arrow.uturn.backward") { deck.undoClose(refocus: nil) })
    }
    if !incognito, !deck.recentlyClosed.isEmpty {
      let tabs = deck.recentlyClosed.map { tab in
        PlusMenuItem(
          tab.displayTitle, subtitle: !tab.host.isEmpty && tab.host != tab.displayTitle ? tab.host : nil, id: String(describing: tab.id)
        ) {
          withAnimation(animation) { deck.reopenClosed(tab) }
        }
      }
      opening.append(PlusMenuItem(String(localized: "Recently Closed Tabs"), systemImage: "clock.arrow.circlepath", submenu: tabs))
    }
    var closing: [PlusMenuItem] = []
    if deck.sideTabCount > 1 {
      closing.append(PlusMenuItem(TabGroupCopy.tidyTabs, systemImage: "sparkles") {
        withAnimation(animation) { deck.tidy() }
      })
    }
    for group in deck.groups {
      closing.append(PlusMenuItem("\(group.name) · \(TabGroupCopy.tabCount(group.tabIDs.count))", systemImage: "rectangle.stack", submenu: [
        PlusMenuItem(
          group.isCollapsed ? TabGroupCopy.expand : TabGroupCopy.collapse,
          systemImage: group.isCollapsed ? "rectangle.expand.vertical" : "rectangle.compress.vertical",
          id: "toggle-\(group.id)"
        ) { withAnimation(animation) { deck.toggleCollapsed(group) } },
        PlusMenuItem(TabGroupCopy.rename, systemImage: "pencil", id: "rename-\(group.id)") { deck.requestRename(group) },
        PlusMenuItem(TabGroupCopy.ungroup, systemImage: "rectangle.stack.badge.minus", id: "ungroup-\(group.id)") {
          withAnimation(animation) { deck.ungroupTabGroup(id: group.id) }
        },
      ], id: "group-\(group.id)"))
    }
    if !incognito, deck.duplicateCount > 0 {
      closing.append(PlusMenuItem(TabCleanupCopy.closeDuplicates(deck.duplicateCount), systemImage: "square.on.square") {
        withAnimation(animation) { deck.closeDuplicates() }
      })
    }
    if incognito {
      if deck.hasIncognitoTabs {
        closing.append(PlusMenuItem(String(localized: "Close Incognito Tabs"), systemImage: "xmark", isDestructive: true) { deck.requestCloseIncognito() })
      }
    } else if !deck.snapshot.tabs.isEmpty {
      closing.append(PlusMenuItem(String(localized: "Close All Tabs"), systemImage: "xmark", isDestructive: true) { deck.requestCloseAll() })
    }
    return closing.isEmpty ? [opening] : [opening, closing]
  }
}

struct MorphID: ViewModifier {
  let id: String
  let namespace: Namespace.ID?

  func body(content: Content) -> some View {
    if let namespace {
      content.glassEffectID(id, in: namespace)
    } else {
      content
    }
  }
}
#endif
