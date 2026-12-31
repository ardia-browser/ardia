#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

struct DeckBottomBar: View {
  let deck: DeckModel
  let gap: CGFloat
  let strip: BarStrip?
  let raisedHandedOff: Bool
  let onSelectSegment: (DeckSegment) -> Void
  let onNewTab: (Bool) -> Void

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var isSearching = false
  @Namespace private var barMorph

  private var incognito: Bool { deck.side.isIncognito }

  var body: some View {
    let layout = AnyLayout.bar(strip: strip, gap: gap)
    GlassEffectContainer(spacing: GlassTokens.barMergeSpacing) {
      layout {
        if isSearching {
          DeckSearchField(deck: deck, autoFocus: true, onDismiss: dismissSearch)
            .besideBarStrip(strip)
            .opacity(raisedHandedOff ? 0 : 1)
            .glassEffectID("deckSearch", in: barMorph)
          DeckSearchCloseButton(incognito: incognito, action: dismissSearch)
            .glassEffectID("deckSearchClose", in: barMorph)
        } else {
          DeckSearchButton(incognito: incognito) {
            withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) {
              isSearching = true
            }
          }
          .opacity(raisedHandedOff ? 0 : 1)
          .raisedInBarStrip(strip)
          .glassEffectID("deckSearch", in: barMorph)
          if strip == nil { Spacer(minLength: 0) }
          DeckSidePill(deck: deck, onSelectSegment: onSelectSegment)
            .besideBarStrip(strip)
            .glassEffectID("deckSidePill", in: barMorph)
          if strip == nil { Spacer(minLength: 0) }
          DeckPlusButton(deck: deck, onNewTab: onNewTab)
        }
      }
    }
    .incognitoGlassScheme(incognito)
    .onChange(of: deck.activeSegment) { _, _ in
      if isSearching { dismissSearch() }
    }
  }

  private func dismissSearch() {
    deck.setQuery("")
    withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) {
      isSearching = false
    }
  }
}

struct DeckSearchButton: View {
  let incognito: Bool
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      DeckGlassCircle(size: BarInsets.control, incognito: incognito, tint: nil) {
        Image(systemName: "magnifyingglass")
          .fixedFont(.init(size: 18, weight: .medium))
          .dynamicTypeSize(.large)
          .foregroundStyle(.primary)
          .frame(width: BarInsets.control, height: BarInsets.control)
      }
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .accessibilityLabel(DeckCopy.searchTabs)
  }
}

struct DeckSearchCloseButton: View {
  let incognito: Bool
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      DeckGlassCircle(size: BarInsets.control, incognito: incognito, tint: nil) {
        Image(systemName: "xmark")
          .fixedFont(.init(size: 16, weight: .semibold))
          .dynamicTypeSize(.large)
          .foregroundStyle(.primary)
          .frame(width: BarInsets.control, height: BarInsets.control)
      }
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .accessibilityLabel("Close Search")
  }
}

struct DeckSidePill: View {
  let deck: DeckModel
  let onSelectSegment: (DeckSegment) -> Void

  @Environment(\.colorScheme) private var scheme
  @Environment(\.glassClarity) private var clarity
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private var incognito: Bool { deck.side.isIncognito }
  private var normalCount: Int { deck.snapshot.tabs(on: .normal).count }
  private var hasGroups: Bool { !deck.normalGroups.isEmpty }

  var body: some View {
    DeckSegmentedControl(
      selection: deck.activeSegment,
      hasGroups: hasGroups,
      normalTitle: DeckCopy.tabCount(normalCount),
      isDark: scheme == .dark || incognito,
      reduceMotion: reduceMotion,
      onSelect: onSelectSegment
    )
    .frame(width: hasGroups ? 176 : 216, height: BarInsets.control)
    .clarityGlass(GlassTokens.glass(clarity: clarity, interactive: true, tint: nil, incognito: incognito), clarity: clarity, in: .capsule)
    .animation(reduceMotion ? Motion.fade : .spring(response: 0.36, dampingFraction: 0.86), value: hasGroups)
    .contextMenu {
      if deck.hasIncognitoTabs {
        Button("Close Incognito Tabs", systemImage: "xmark", role: .destructive) { deck.requestCloseIncognito() }
      }
    }
    .accessibilityAction(named: "Close Incognito Tabs") { deck.requestCloseIncognito() }
  }
}

private struct DeckSegmentedControl: UIViewRepresentable {
  let selection: DeckSegment
  let hasGroups: Bool
  let normalTitle: String
  let isDark: Bool
  let reduceMotion: Bool
  let onSelect: (DeckSegment) -> Void

  private var segments: [DeckSegment] {
    hasGroups ? [.incognito, .normal, .groups] : [.incognito, .normal]
  }

  private static let symbols = ["eyes", "square.on.square", "rectangle.stack"]

  func makeCoordinator() -> Coordinator {
    Coordinator(segments: segments, onSelect: onSelect)
  }

  func makeUIView(context: Context) -> UISegmentedControl {
    let control = TallSegmentedControl()
    control.backgroundColor = .clear
    let font = UIFont.systemFont(ofSize: 15, weight: .semibold)
    control.setTitleTextAttributes([.font: font, .foregroundColor: UIColor.secondaryLabel, .baselineOffset: 1.5], for: .normal)
    control.setTitleTextAttributes([.font: font, .foregroundColor: UIColor.label, .baselineOffset: 1.5], for: .selected)
    control.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .valueChanged)
    sync(control, coordinator: context.coordinator, animated: false)
    return control
  }

  func updateUIView(_ control: UISegmentedControl, context: Context) {
    context.coordinator.onSelect = onSelect
    sync(control, coordinator: context.coordinator, animated: !reduceMotion)
  }

  private func sync(_ control: UISegmentedControl, coordinator: Coordinator, animated: Bool) {
    let targetSegments = segments
    let modeChanged = coordinator.hasGroups != hasGroups
    coordinator.segments = targetSegments
    coordinator.hasGroups = hasGroups
    if modeChanged || control.numberOfSegments != targetSegments.count {
      let rebuild = {
        control.removeAllSegments()
        if hasGroups {
          let config = UIImage.SymbolConfiguration(pointSize: 17, weight: .medium)
          for (i, symbol) in Self.symbols.enumerated() {
            let image = UIImage(systemName: symbol, withConfiguration: config) ?? UIImage()
            control.insertSegment(with: image, at: i, animated: false)
          }
        } else {
          control.insertSegment(withTitle: DeckCopy.incognito, at: 0, animated: false)
          control.insertSegment(withTitle: normalTitle, at: 1, animated: false)
        }
      }
      if animated && control.numberOfSegments > 0 {
        UIView.transition(with: control, duration: 0.24, options: [.transitionCrossDissolve, .allowUserInteraction], animations: rebuild)
      } else {
        rebuild()
      }
    } else if !hasGroups, control.titleForSegment(at: 1) != normalTitle {
      control.setTitle(normalTitle, forSegmentAt: 1)
    }
    control.selectedSegmentTintColor = isDark ? nil : UIColor(SemanticColor.panel.color.opacity(0.42))
    let index = targetSegments.firstIndex(of: selection) ?? 1
    if control.selectedSegmentIndex != index {
      control.selectedSegmentIndex = index
    }
    if hasGroups {
      let labels = [DeckCopy.incognito, normalTitle, "Tab Groups"]
      for (i, label) in labels.enumerated() {
        control.imageForSegment(at: i)?.accessibilityLabel = label
      }
    }
  }

  final class TallSegmentedControl: UISegmentedControl {
    override var intrinsicContentSize: CGSize {
      CGSize(width: super.intrinsicContentSize.width, height: BarInsets.control)
    }
  }

  final class Coordinator: NSObject {
    var segments: [DeckSegment]
    var hasGroups: Bool?
    var onSelect: (DeckSegment) -> Void

    init(segments: [DeckSegment], onSelect: @escaping (DeckSegment) -> Void) {
      self.segments = segments
      self.onSelect = onSelect
    }

    @objc func changed(_ sender: UISegmentedControl) {
      guard segments.indices.contains(sender.selectedSegmentIndex) else { return }
      onSelect(segments[sender.selectedSegmentIndex])
    }
  }
}

struct DeckSearchField: View {
  let deck: DeckModel
  var autoFocus = false
  var onDismiss: () -> Void = {}

  @State private var text = ""
  @FocusState private var focused: Bool
  @Environment(\.glassClarity) private var clarity

  var body: some View {
    HStack(spacing: Spacing.tight) {
      Image(systemName: "magnifyingglass")
        .fixedFont(.init(size: 14, weight: .medium))
        .dynamicTypeSize(.large)
        .foregroundStyle(.primary)
        .accessibilityHidden(true)
      TextField(DeckCopy.searchTabs, text: $text)
        .font(.callout)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .submitLabel(.search)
        .focused($focused)
        .onSubmit {
          focused = false
          if text.isEmpty { onDismiss() }
        }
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
    .onAppear {
      text = deck.query
      if autoFocus { focused = true }
    }
    .onChange(of: text) { _, query in deck.setQuery(query) }
    .onChange(of: deck.side) { _, _ in text = "" }
    .onChange(of: deck.query) { _, query in
      if query != text { text = query }
    }
  }
}

struct DeckPlusButton: View {
  let deck: DeckModel
  let onNewTab: (Bool) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.searchMorphNamespace) private var morph
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.glassClarity) private var clarity
  @Environment(\.barPreferences) private var barPreferences

  private var incognito: Bool { deck.side.isIncognito }
  private var tint: RGBA? { barPreferences.glassTint(for: app.spaceLook, incognito: incognito) }

  var body: some View {
    Button {
      app.haptics.play(.snap)
      onNewTab(incognito)
    } label: {
      Image(systemName: "plus")
        .fixedFont(.init(size: 18, weight: .medium))
        .dynamicTypeSize(.large)
        .foregroundStyle(.primary)
        .handedOff(app.shell.search?.anchor == .deckPlus)
        .frame(width: BarInsets.control, height: BarInsets.control)
        .contentShape(.circle)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .materializedGlass(
      true,
      GlassTokens.glass(clarity: clarity, interactive: true, tint: tint, incognito: incognito),
      in: .circle,
      handedOff: app.shell.search?.anchor == .deckPlus,
      clarity: clarity
    )
    .modifier(MorphID(id: SearchAnchorID.deckPlus.rawValue, namespace: morph))
    .searchAnchor(.deckPlus, shape: .circle, glyph: .symbol("plus"), tint: tint)
    .contextMenu { menu }
    .roundMenuPreview()
    .accessibilityLabel(incognito ? "New Incognito Tab" : "New Tab")
    .asks {
      $0.confirmationDialog(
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
  }

  private var confirmationShown: Binding<Bool> {
    Binding(
      get: { deck.confirmation != nil },
      set: { if !$0 { deck.confirmation = nil } }
    )
  }

  @ViewBuilder
  private var menu: some View {
    let animation = Motion.layout.animation(reduceMotion: reduceMotion)
    if incognito {
      Button("New Tab", systemImage: "plus") { onNewTab(false) }
      Button { onNewTab(true) } label: { Label("New Incognito Tab", symbol: ArdiaSymbol.eyes) }
    } else {
      Button { onNewTab(true) } label: { Label("New Incognito Tab", symbol: ArdiaSymbol.eyes) }
    }
    if deck.snapshot.canReopen {
      Button("Reopen Last Closed Tab", systemImage: "arrow.uturn.backward") { deck.undoClose(refocus: nil) }
    }
    if !incognito, !deck.recentlyClosed.isEmpty {
      Menu {
        ForEach(deck.recentlyClosed) { tab in
          Button {
            withAnimation(animation) { deck.reopenClosed(tab) }
          } label: {
            Text(tab.displayTitle)
            if !tab.host.isEmpty, tab.host != tab.displayTitle { Text(tab.host) }
          }
          .accessibilityHint("Reopens this tab.")
        }
      } label: {
        Label("Recently Closed Tabs", systemImage: "clock.arrow.circlepath")
      }
    }
    Divider()
    if deck.sideTabCount > 1 {
      Button(TabGroupCopy.tidyTabs, systemImage: "sparkles") {
        withAnimation(animation) { deck.tidy() }
      }
      .accessibilityHint(TabGroupCopy.tidyHint)
    }
    ForEach(deck.groups) { group in
      DeckGroupMenuRow(
        group: group,
        onToggle: { withAnimation(animation) { deck.toggleCollapsed(group) } },
        onRename: { deck.requestRename(group) },
        onUngroup: { withAnimation(animation) { deck.ungroupTabGroup(id: group.id) } }
      )
    }
    if !incognito, deck.duplicateCount > 0 {
      Button(TabCleanupCopy.closeDuplicates(deck.duplicateCount), systemImage: "square.on.square") {
        withAnimation(animation) { deck.closeDuplicates() }
      }
    }
    if incognito {
      if deck.hasIncognitoTabs {
        Button("Close Incognito Tabs", systemImage: "xmark", role: .destructive) { deck.requestCloseIncognito() }
      }
    } else if !deck.snapshot.tabs.isEmpty {
      Button("Close All Tabs", systemImage: "xmark", role: .destructive) { deck.requestCloseAll() }
    }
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
