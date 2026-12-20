import ArdiaDesign
import ArdiaShell
import SwiftUI

struct SearchPinActions {
  var open: (PinnedLink) -> Void
  var copyLink: (String) -> Void
  var share: (String) -> Void
}

nonisolated struct SearchListScroll: Equatable, Sendable {
  var scrolls = false
  var hiddenAbove = false

  static let rest = SearchListScroll()

  init(scrolls: Bool = false, hiddenAbove: Bool = false) {
    self.scrolls = scrolls
    self.hiddenAbove = hiddenAbove
  }

  init(contentHeight: CGFloat, containerHeight: CGFloat, offset: CGFloat, insetTop: CGFloat, insetBottom: CGFloat) {
    scrolls = contentHeight + insetTop + insetBottom - containerHeight > Self.slack
    hiddenAbove = offset + insetTop > Self.slack
  }

  static let slack: CGFloat = 1
}

struct SearchCompanion: View {
  let query: SearchQuery
  let width: CGFloat
  let allowsPins: Bool
  let menusLive: Bool
  let fontScale: CGFloat
  let placement: RowPlacement
  let inset: CGFloat
  let listTop: CGFloat
  let rowActions: SearchRowActions
  let pinActions: SearchPinActions
  let close: () -> Void
  var scrolled: (SearchListScroll) -> Void = { _ in }

  @State private var position = ScrollPosition(idType: String.self)

  private var highlightedID: String? {
    guard let index = query.highlighted, query.rows.indices.contains(index) else { return nil }
    return query.rows[index].id
  }

  private var wraps: Bool { fontScale > LargeTextThreshold.wrapsSearchRows }

  private var showsPins: Bool { query.showsPins && allowsPins }

  var body: some View {
    ZStack {
      if query.showsIncognitoCaption {
        incognitoCaption.frame(maxHeight: .infinity)
      }
      scrollingSuggestions
    }
    .padding(.top, listTop)
    .onChange(of: highlightedID) { _, id in
      if let id {
        position.scrollTo(id: id)
      } else {
        position.scrollTo(edge: .top)
      }
    }
    .onChange(of: query.text) { position.scrollTo(edge: .top) }
    .animation(Motion.fade, value: query.showsPins)
  }

  private var incognitoCaption: some View {
    Text("You’re browsing Incognito")
      .textRole(.supporting)
      .fontWeight(.medium)
      .multilineTextAlignment(.center)
      .foregroundStyle(IncognitoColors.caption.color)
      .padding(.horizontal, Spacing.page)
      .frame(maxWidth: .infinity)
      .transition(.opacity)
  }

  private var suggestions: some View {
    VStack(spacing: 0) {
      if showsPins {
        SearchPinsRow(
          pins: query.idle.pins,
          width: width - 2 * inset,
          columnLimit: .max,
          menusLive: menusLive,
          actions: pinActions
        )
        .padding(.bottom, PinMetrics.side)
        .transition(.opacity)
      }
      rows
    }
    .padding(.horizontal, inset)
  }

  private var scrollingSuggestions: some View {
    ScrollView {
      suggestions
    }
    .defaultScrollAnchor(.top)
    .scrollPosition($position)
    .scrollBounceBehavior(.basedOnSize)
    .scrollDismissesKeyboard(.never)
    .scrollIndicators(.hidden)
    .transaction(value: allowsPins) { $0.animation = nil }
    .onTapGesture(perform: close)
    .onScrollGeometryChange(for: SearchListScroll.self) { geometry in
      SearchListScroll(
        contentHeight: geometry.contentSize.height,
        containerHeight: geometry.containerSize.height,
        offset: geometry.contentOffset.y,
        insetTop: geometry.contentInsets.top,
        insetBottom: geometry.contentInsets.bottom
      )
    } action: { _, now in
      scrolled(now)
    }
  }

  private var rows: some View {
    let typed = query.text
    let highlighted = query.highlighted
    let incognito = query.incognito
    let sections = SearchRowSection.split(query.rows)
    return VStack(spacing: 0) {
      ForEach(sections) { section in
        ForEach(section.entries, id: \.row.id) { entry in
          SearchRowView(
            row: entry.row,
            typedPrefix: entry.row.typedPrefixLength(for: typed),
            incognito: incognito,
            highlighted: highlighted == entry.index,
            wraps: wraps,
            placement: placement,
            actions: rowActions
          )
          .equatable()
          .accessibilitySortPriority(1 / Double(entry.index + 1))
        }
      }
    }
    .scrollTargetLayout()
  }
}

struct SearchFieldControls {
  var field: SearchFieldActions
  var clear: () -> Void
  var voice: () -> Void
  var toggleIncognito: () -> Void
}

struct SearchFieldContent: View {
  let query: SearchQuery
  let wantsFocus: Bool
  let selectAllToken: Int
  let fontScale: CGFloat
  let accent: Color
  let controls: SearchFieldControls

  @Environment(\.colorScheme) private var scheme

  var body: some View {
    HStack(spacing: SearchGeometry.accessorySpacing) {
      if let scope = query.scope {
        SearchScopePill(scope: scope, incognito: query.incognito, accent: accent) { _ = controls.field.leaveScope() }
      }
      SearchInputLayout {
        SearchTextField(
          text: query.text,
          completion: query.completion,
          wantsFocus: wantsFocus,
          selectsAllOnFocus: query.context.currentPage != nil,
          selectAllToken: selectAllToken,
          fontSize: FixedFont.searchField.scaledSize(fontScale: fontScale),
          incognito: query.incognito,
          accent: accent,
          placeholder: query.placeholder,
          offersScope: query.offeredScope != nil,
          actions: controls.field
        )
        .frame(maxWidth: .infinity)
        .accessibilitySortPriority(2)
        accessories
        Text(verbatim: query.text.isEmpty ? query.placeholder : "")
          .fixedFont(.searchField)
          .fixedSize()
          .hidden()
      }
    }
    .animation(Motion.fade, value: query.scope)
  }

  private var accessoryInk: Color {
    SearchInk.color(SearchInk.tertiary, scheme: scheme, incognito: query.incognito)
  }

  private var accessories: some View {
    HStack(spacing: 0) {
      if let offered = query.offeredScope, query.scope == nil {
        SearchScopeOffer(scope: offered, incognito: query.incognito) { _ = controls.field.acceptScope() }
      }
      if !query.text.isEmpty {
        Button(action: controls.clear) {
          Label("Clear Text", systemImage: "xmark.circle.fill")
            .font(.system(size: SearchGeometry.accessoryGlyph))
            .frame(width: HitTarget.minimum, height: HitTarget.minimum)
            .contentShape(.rect)
        }
        .padding(.trailing, SearchGeometry.clearGap)
        .labelStyle(.iconOnly)
        .foregroundStyle(accessoryInk)
        .buttonStyle(.ardiaGlyphOnGlass)
      }
      IncognitoToggle(
        isOn: query.incognito,
        showsAccessory: query.text.isEmpty && fontScale <= LargeTextThreshold.hidesVoiceButton,
        voice: controls.voice,
        toggle: controls.toggleIncognito
      )
    }
    .animation(Motion.fade, value: query.offeredScope)
  }
}

private struct SearchInputLayout: Layout {
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    let width = proposal.width ?? (subviews[2].sizeThatFits(.unspecified).width
      + SearchGeometry.accessorySpacing + subviews[1].sizeThatFits(.unspecified).width)
    return CGSize(width: min(width, .greatestFiniteMagnitude), height: HitTarget.minimum)
  }

  func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
    let field = subviews[0]
    let accessories = subviews[1]
    let placeholder = subviews[2]
    let available = max(0, bounds.width - SearchGeometry.accessorySpacing)
    let remaining = max(0, available - placeholder.sizeThatFits(.unspecified).width)
    let accessoryProposal = ProposedViewSize(width: remaining, height: bounds.height)
    let width = accessories.sizeThatFits(accessoryProposal).width
    accessories.place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing, proposal: accessoryProposal)
    field.place(
      at: CGPoint(x: bounds.minX, y: bounds.midY),
      anchor: .leading,
      proposal: ProposedViewSize(width: max(0, available - width), height: bounds.height)
    )
    placeholder.place(at: bounds.origin, proposal: .unspecified)
  }
}
