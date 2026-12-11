import ArdiaDesign
import ArdiaShell
import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

enum MorphPhase: Equatable {
  case anchored
  case open
  case closing
}

struct SearchStage: View {
  let model: AppModel
  let session: SearchSession

  @State private var query: SearchQuery
  @State private var phase = MorphPhase.anchored
  @State private var contentShown = false
  @State private var glyphShown = true
  @State private var tintShown = true
  @State private var backdropShown = false
  @State private var wantsFocus = true
  @State private var drag: CGFloat = 0
  @State private var keyboardOverlap: CGFloat = 0
  @State private var pinnedRaise: CGFloat?
  @State private var departing = false
  @State private var selectAllToken = 0
  @State private var pendingDelete: String?
  @Namespace private var localMorph

  @Environment(\.searchMorphNamespace) private var sharedMorph
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @Environment(\.colorScheme) private var scheme

  init(model: AppModel, session: SearchSession) {
    self.model = model
    self.session = session
    let page = session.anchor == .address ? model.selectedTab.flatMap { tab in
      tab.hasPage ? SearchContext.CurrentPage(url: tab.url, title: tab.title, tabID: tab.id) : nil
    } : nil
    _query = State(initialValue: SearchQuery(
      core: model.core,
      context: SearchContext(currentPage: page),
      incognito: session.incognito || model.isIncognito
    ))
  }

  private var fontScale: CGFloat { Typography.fontScale(for: dynamicTypeSize) }
  private var fieldHeight: CGFloat { SearchGeometry.fieldHeight(fontScale: fontScale) }
  private var morphID: String { (session.anchor ?? .startPlus).rawValue }
  private var namespace: Namespace.ID { sharedMorph ?? localMorph }
  private var incognito: Bool { query.incognito }
  private var accent: Color {
    RGBA(SpaceInk.accent(for: model.spaceLook, dark: scheme == .dark || incognito).ink).color
  }

  var body: some View {
    GeometryReader { proxy in
      ZStack(alignment: .bottom) {
        backdrop
        GlassEffectContainer(spacing: GlassTokens.barMergeSpacing) {
          ZStack(alignment: .bottom) {
            if !reduceMotion {
              lead(container: proxy.size, raise: raise(proxy))
            }
            VStack(spacing: 0) {
              companion(width: proxy.size.width)
                .opacity(contentShown ? companionOpacity(height: proxy.size.height) : 0)
              fieldBar(height: proxy.size.height, raise: raise(proxy))
                .padding(.horizontal, SearchGeometry.fieldSideInset)
                .padding(.top, SearchGeometry.fieldKeyboardGap)
                .padding(.bottom, SearchGeometry.fieldKeyboardGap + raise(proxy))
            }
            .offset(y: departing ? -SearchGeometry.departLift : SearchDismiss.offset(for: drag))
            .opacity(departing ? 0 : 1)
          }
          .incognitoGlassScheme(incognito)
        }
      }
    }
    .ignoresSafeArea(.keyboard)
    .onKeyboardOverlapChange { overlap, duration in
      if overlap > 0 { KeyboardMemory.overlap = overlap }
      if duration > 0 { KeyboardMemory.duration = duration }
      guard overlap != keyboardOverlap else { return }
      withAnimation(reduceMotion ? nil : KeyboardCurve.animation(duration: duration)) {
        keyboardOverlap = overlap
        if overlap > 0, drag == 0 { pinnedRaise = nil }
      }
    }
    .accessibilityAddTraits(.isModal)
    .accessibilityAction(.escape) { close(fromDrag: false) }
    .confirmationDialog(
      "Delete This Search?",
      isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
      titleVisibility: .visible,
      presenting: pendingDelete
    ) { text in
      Button("Delete", role: .destructive) {
        model.haptics.play(.warning)
        Task { await query.forget(text) }
      }
    } message: { text in
      Text("“\(text)” will be removed from your history on this iPhone.")
    }
    .onAppear(perform: open)
    .onChange(of: session.query) { _, text in
      query.update(text)
      if query.context.currentPage != nil { selectAllToken += 1 }
    }
    .task { await query.start() }
  }

  private var backdrop: some View {
    ZStack {
      SearchBackdrop(shown: backdropShown, incognito: incognito, reduceMotion: reduceMotion)
        .opacity(backdropOpacity)
      Color.clear
        .contentShape(.rect)
        .onTapGesture { close(fromDrag: false) }
        .accessibilityElement()
        .accessibilityLabel("Close Search")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { close(fromDrag: false) }
        .accessibilitySortPriority(-1)
    }
    .ignoresSafeArea()
  }

  private var backdropOpacity: Double {
    guard drag > 0 else { return 1 }
    return max(1 - drag / 400, 0)
  }

  private func companionOpacity(height: CGFloat) -> Double {
    guard drag > 0 else { return 1 }
    return max(1 - drag / (height + SearchDismiss.upwardLimit), 0)
  }

  private func raise(_ proxy: GeometryProxy) -> CGFloat {
    pinnedRaise ?? max(keyboardOverlap - proxy.safeAreaInsets.bottom, 0)
  }

  private func lead(container: CGSize, raise: CGFloat) -> some View {
    let anchorFrame = session.anchor.flatMap { model.searchAnchors[$0]?.frame }
    let field = SearchGeometry.fieldFrame(container: container, height: fieldHeight, bottomInset: raise)
    let frame = SearchGeometry.leadFrame(anchor: anchorFrame, field: field)
    return Color.clear
      .frame(width: frame.width, height: frame.height)
      .matchedGeometryEffect(id: SearchGeometry.leadID, in: localMorph, properties: .frame, isSource: true)
      .position(x: frame.midX, y: frame.midY)
      .frame(width: container.width, height: container.height)
      .allowsHitTesting(false)
      .accessibilityHidden(true)
  }

  private var anchorTint: RGBA? {
    session.anchor.flatMap { model.searchAnchors[$0]?.tint }
  }

  private var fieldGlass: Glass {
    guard let anchorTint, !incognito else { return .regular }
    return .regular.tint(anchorTint.color.opacity(tintShown ? 1 : 0))
  }

  private var anchorGlyph: SearchAnchorGlyph? {
    session.anchor.flatMap { model.searchAnchors[$0]?.glyph }
  }

  @ViewBuilder
  private var leadGlyph: some View {
    switch anchorGlyph {
    case .symbol(let name):
      Image(systemName: name).font(.system(size: 18, weight: .medium)).foregroundStyle(.primary)
    case .host(let host):
      Text(host).fixedFont(.barHost).foregroundStyle(.primary).lineLimit(1)
        .padding(.horizontal, SearchGeometry.hostLeading)
    case .some(.none), nil:
      EmptyView()
    }
  }

  private var glyphAlignment: Alignment {
    if case .host = anchorGlyph { return .leading }
    return .center
  }

  private func fieldBar(height: CGFloat, raise: CGFloat) -> some View {
    HStack(spacing: SearchGeometry.accessorySpacing) {
      SearchTextField(
        text: query.text,
        completion: query.completion,
        wantsFocus: wantsFocus,
        selectsAllOnFocus: query.context.currentPage != nil,
        selectAllToken: selectAllToken,
        fontSize: FixedFont.searchField.scaledSize(fontScale: fontScale),
        incognito: incognito,
        accent: accent,
        actions: SearchFieldActions(
          change: { text, deletion in query.update(text, isDeletion: deletion) },
          submit: { apply(query.commitTyped()) },
          escape: { close(fromDrag: false) },
          arrow: { up in query.moveHighlight(up: up) },
          accept: { query.acceptCompletion() },
          dismissCompletion: { query.dismissCompletion() }
        )
      )
      .frame(maxWidth: .infinity)
      .accessibilitySortPriority(2)
      accessories
    }
    .padding(.leading, SearchGeometry.fieldLeading)
    .padding(.trailing, SearchGeometry.fieldTrailing)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .opacity(contentShown ? 1 : 0)
    .overlay(alignment: glyphAlignment) {
      leadGlyph
        .opacity(glyphShown && !reduceMotion ? 1 : 0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
    .clipShape(.capsule)
    .contentShape(.capsule)
    .glassEffect(fieldGlass, in: .capsule)
    .matchedGeometryEffect(id: phase == .open ? SearchGeometry.fieldID : SearchGeometry.leadID, in: localMorph, properties: .frame, isSource: false)
    .frame(height: fieldHeight)
    .simultaneousGesture(dismissDrag(height: height, raise: raise))
  }

  private var accessories: some View {
    HStack(spacing: 0) {
      Group {
        if !query.text.isEmpty {
          Button("Clear Text", systemImage: "xmark.circle.fill") {
            query.update("", isDeletion: true)
            wantsFocus = true
          }
          .font(.system(size: SearchGeometry.accessoryGlyph))
          .foregroundStyle(.tertiary)
        } else if showsVoice {
          Button("Voice Search", systemImage: "mic") {
            model.present(.voiceSearch, from: .voice)
          }
          .font(.system(size: SearchGeometry.accessoryGlyph))
          .foregroundStyle(.tertiary)
          .presentationSource(.voice)
          .transition(.opacity.combined(with: .offset(x: -8)).animation(Motion.fade))
        }
      }
      .labelStyle(.iconOnly)
      .buttonStyle(.plain)
      .frame(width: HitTarget.minimum, height: HitTarget.minimum)
      IncognitoToggle(isOn: incognito, showsWord: fontScale <= LargeTextThreshold.hidesVoiceButton) {
        let next = !incognito
        query.setIncognito(next)
        model.isIncognito = next
      }
    }
    .animation(Motion.fade, value: query.text.isEmpty)
  }

  private var showsVoice: Bool {
    !incognito && fontScale <= LargeTextThreshold.hidesVoiceButton && VoiceAvailability.isAvailable
  }

  private func companion(width: CGFloat) -> some View {
    ZStack(alignment: .bottom) {
      if query.showsIncognitoCaption {
        Text("You’re browsing Incognito")
          .font(.system(size: 16, weight: .medium))
          .foregroundStyle(Color(red: 235 / 255, green: 235 / 255, blue: 245 / 255).opacity(0.5))
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .transition(.opacity)
      }
      ScrollView {
        VStack(spacing: 0) {
          if query.showsPins, phase == .open {
            SearchPinsRow(
              pins: query.idle.pins,
              width: width,
              showsTitles: fontScale < LargeTextThreshold.hidesPinTitles,
              open: { url in openPin(url) },
              copyLink: copy,
              share: share
            )
            .transition(.opacity)
          }
          rows
        }
      }
      .defaultScrollAnchor(.bottom, for: .alignment)
      .defaultScrollAnchor(.bottom, for: .initialOffset)
      .defaultScrollAnchor(.bottom, for: .sizeChanges)
      .scrollBounceBehavior(.basedOnSize)
      .scrollDismissesKeyboard(.never)
      .scrollIndicators(.hidden)
      .onTapGesture { close(fromDrag: false) }
    }
    .padding(.top, SearchGeometry.companionTop)
    .animation(Motion.fade, value: query.showsPins)
  }

  private var rows: some View {
    let ordered = Array(query.rows.enumerated()).reversed()
    return VStack(spacing: 0) {
      ForEach(Array(ordered), id: \.element.id) { index, row in
        SearchRowView(
          row: row,
          typed: query.text,
          incognito: incognito,
          highlighted: query.highlighted == index,
          wraps: fontScale > LargeTextThreshold.wrapsSearchRows,
          actions: rowActions
        )
        .accessibilitySortPriority(1)
        if index > 0 {
          Rectangle()
            .fill(Color.separator)
            .frame(height: 1 / 3)
            .padding(.leading, RowMetrics.separatorInset)
            .accessibilityHidden(true)
        }
      }
    }
    .padding(.horizontal, SearchGeometry.rowsSide)
  }

  private var rowActions: SearchRowActions {
    SearchRowActions(
      open: { row in apply(query.commit(row)) },
      fill: { row in apply(query.commit(row)) },
      copyLink: copy,
      copyValue: { value in
        copy(value)
      },
      share: share,
      openOtherSide: { row in
        switch query.commit(row) {
        case .open(let url, let side): apply(.open(url, incognito: !side))
        case .switchTab: if let url = row.pageURL, let validated = try? model.core.validateExternalUrl(url, source: .typed) { apply(.open(validated, incognito: !incognito)) }
        case .fillField: if let url = row.pageURL, let validated = try? model.core.validateExternalUrl(url, source: .typed) { apply(.open(validated, incognito: !incognito)) }
        case let other: apply(other)
        }
      },
      delete: { text in pendingDelete = text }
    )
  }

  private func dismissDrag(height containerHeight: CGFloat, raise: CGFloat) -> some Gesture {
    DragGesture(minimumDistance: SearchDismiss.activation, coordinateSpace: .global)
      .onChanged { value in
        guard abs(value.translation.width) < SearchDismiss.horizontalFailure || abs(value.translation.height) > abs(value.translation.width) else { return }
        if pinnedRaise == nil { pinnedRaise = raise }
        drag = value.translation.height
        if drag > SearchDismiss.keyboardRelease, wantsFocus { wantsFocus = false }
      }
      .onEnded { value in
        let height = value.translation.height
        if SearchDismiss.shouldDismiss(translation: height, velocity: value.velocity.height, height: containerHeight) {
          close(fromDrag: true, velocity: value.velocity.height)
        } else {
          withAnimation(Motion.handoff.animation(reduceMotion: reduceMotion)) { drag = 0 }
          wantsFocus = true
        }
      }
  }

  private func open() {
    if !session.query.isEmpty {
      query.update(session.query)
      if query.context.currentPage != nil { selectAllToken += 1 }
    }
    wantsFocus = true
    backdropShown = true
    if reduceMotion {
      phase = .open
      glyphShown = false
      tintShown = false
      withAnimation(Motion.fade) { contentShown = true }
      return
    }
    Task { @MainActor in
      await Task.yield()
      guard phase == .anchored else { return }
      withAnimation(Motion.layout.animation) {
        phase = .open
        tintShown = false
      }
      if let expected = KeyboardMemory.overlap {
        withAnimation(KeyboardCurve.animation(duration: KeyboardMemory.duration)) { keyboardOverlap = expected }
      }
      withAnimation(SearchMorph.glyphOut) { glyphShown = false }
      withAnimation(Motion.fade) { contentShown = true }
    }
  }

  private func close(fromDrag: Bool, velocity: CGFloat = 0) {
    guard phase != .closing, !departing else { return }
    query.cancel()
    wantsFocus = false
    backdropShown = false
    model.isSearchClosing = true
    if fromDrag { model.haptics.play(.commit) }
    if reduceMotion {
      withAnimation(Motion.fade) {
        contentShown = false
        drag = 0
      } completion: {
        handBack()
      }
      return
    }
    withAnimation(SearchMorph.contentOut) { contentShown = false }
    withAnimation(SearchMorph.glyphIn) { glyphShown = true }
    let fold = fromDrag ? Motion.handoff.animation(velocity: velocity, over: max(SearchDismiss.foldDistance - drag, 1)) : Motion.layout.animation
    withAnimation(KeyboardCurve.animation(duration: KeyboardMemory.duration)) { keyboardOverlap = 0 }
    withAnimation(fold) {
      phase = .closing
      tintShown = true
      pinnedRaise = nil
      drag = 0
    } completion: {
      handBack()
    }
  }

  private func handBack() {
    var transaction = Transaction()
    transaction.disablesAnimations = true
    withTransaction(transaction) { model.send(.closeSearch) }
  }

  private func apply(_ outcome: SearchOutcome) {
    switch outcome {
    case .open(let url, let incognito):
      depart {
        if session.anchor == .address {
          model.loadInSelectedTab(url, isPrivate: incognito)
        } else {
          model.openPage(url, isPrivate: incognito)
        }
      }
    case .switchTab(let id):
      depart { model.selectTab(id: id) }
    case .copy(let value):
      copy(value)
      model.toasts.show(Toast(key: "copied", title: String(localized: "Copied \(value)"), systemImage: "equal.circle", outcome: .success))
    case .browseForMe:
      depart {
        model.send(.closeSearch)
        model.send(.presentCover(.browseForMe))
      }
    case .fillField(let url):
      query.update(url)
      wantsFocus = true
    case .refused:
      model.haptics.play(.error)
      model.toasts.show(Toast(key: "refused", title: "Ardia Can’t Open This Address", systemImage: "exclamationmark.triangle", outcome: .error))
    case .nothing:
      break
    }
  }

  private func depart(then action: @escaping () -> Void) {
    guard !departing else { return }
    query.cancel()
    wantsFocus = false
    backdropShown = false
    withAnimation(reduceMotion ? Motion.fade : Motion.depart.animation) {
      departing = true
    } completion: {
      action()
    }
  }

  private func openPin(_ url: String) {
    guard let validated = try? model.core.validateExternalUrl(url, source: .sync) else { return apply(.refused) }
    apply(.open(validated, incognito: false))
  }

  private func copy(_ value: String) {
    #if canImport(UIKit)
    UIPasteboard.general.string = SearchInput.clamp(value, toUTF8: SearchInput.longestPaste)
    #endif
  }

  private func share(_ url: String) {
    model.send(.present(.share(url: url)))
  }
}
