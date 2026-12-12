#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import SwiftUI

struct BarActions {
  var openDeck: () -> Void
  var editAddress: () -> Void
  var newTabSearch: () -> Void
  var pageMenu: () -> Void
  var expand: () -> Void
  var copyLink: () -> Void
  var share: () -> Void
  var pasteAndGo: () -> Void
  var reload: () -> Void
  var selectTab: (String) -> Void
  var closeTab: () -> Void
  var newTab: (_ incognito: Bool) -> Void
  var openDownloads: () -> Void
  var previousTab: () -> Void
  var nextTab: () -> Void
}

struct RecentTab: Identifiable, Hashable {
  let id: String
  let title: String
  let isPrivate: Bool
}

struct PageBar: View {
  let geometry: BarGeometry
  let page: PageState
  let presentation: BarPresentation
  let faces: [TabStackGlyph.Face]
  let recentTabs: [RecentTab]
  let tint: RGBA?
  let lineColor: RGB
  let hiddenAnchor: SearchAnchorID?
  let downloads: DownloadCenter
  let snapshots: (any TabSnapshotProviding)?
  let actions: BarActions

  @Environment(\.searchMorphNamespace) private var morph
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @State private var pillWidth: CGFloat = 120
  @State private var labelWidth: CGFloat = 100
  @State private var labelSlot: CGFloat = 200

  private var hostSize: CGFloat { FixedFont.barHost.scaledSize(fontScale: Typography.fontScale(for: dynamicTypeSize)) }

  private var fold: CGFloat { presentation == .folded ? 1 : 0 }
  private var hidden: Bool { presentation == .hidden }
  private var incognito: Bool { page.isPrivate }

  var body: some View {
    GlassEffectContainer(spacing: GlassTokens.barMergeSpacing) {
      ZStack {
        row
        if reduceMotion {
          addressShape
            .id(presentation == .folded)
            .transition(.opacity)
        } else {
          addressShape
        }
      }
    }
    .frame(width: geometry.screen.width, height: geometry.screen.height, alignment: .topLeading)
    .offset(y: hidden ? 30 : 0)
    .opacity(hidden ? 0 : 1)
    .allowsHitTesting(!hidden)
    .accessibilityHidden(hidden)
    .animation(Motion.layout.animation(reduceMotion: reduceMotion), value: presentation)
    .incognitoGlassScheme(incognito)
  }

  private var anchorTint: RGBA? { incognito ? nil : tint }

  private var glass: Glass {
    GlassTokens.glass(interactive: true, tint: tint, incognito: incognito)
  }

  private var row: some View {
    let slide = reduceMotion ? 0 : geometry.sideSlide * fold
    let scale = reduceMotion ? 1 : 1 - (1 - BarGeometry.foldScale) * fold
    let shown = fold < 0.5
    return ZStack {
      tabsButton
        .frame(width: geometry.control, height: geometry.control)
        .materializedGlass(shown, glass, in: .circle)
        .position(x: geometry.tabsButton.midX + slide, y: geometry.tabsButton.midY)
      plusButton
        .handedOff(hiddenAnchor == .barPlus)
        .frame(width: geometry.control, height: geometry.control)
        .materializedGlass(shown, glass, in: .circle, handedOff: hiddenAnchor == .barPlus)
        .searchAnchor(.barPlus, shape: .circle, glyph: .symbol("plus"), tint: anchorTint)
        .modifier(MorphID(id: .barPlus, namespace: morph))
        .position(x: geometry.plusButton.midX - slide, y: geometry.plusButton.midY)
    }
    .frame(width: geometry.screen.width, height: geometry.screen.height)
    .scaleEffect(scale, anchor: UnitPoint(x: 0.5, y: geometry.centerY / max(geometry.screen.height, 1)))
    .opacity(reduceMotion ? 1 - fold : 1)
    .allowsHitTesting(fold == 0)
    .accessibilityHidden(fold > 0)
  }

  private var tabsButton: some View {
    Button(action: actions.openDeck) {
      TabStackGlyph(faces: faces, snapshots: snapshots)
        .opacity(1 - fold)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .roundMenuPreview()
    .contextMenu { tabsMenu }
    .accessibilityLabel(String(localized: "Tabs"))
    .accessibilityShowsLargeContentViewer {
      Label(String(localized: "Tabs"), systemImage: "square.on.square")
    }
    .accessibilityValue(faces.count == 1 ? String(localized: "1 tab") : String(localized: "\(faces.count) tabs"))
    .accessibilityHint(String(localized: "Touch and hold for recent tabs."))
    .accessibilityAction(named: String(localized: "Previous Tab"), actions.previousTab)
    .accessibilityAction(named: String(localized: "Next Tab"), actions.nextTab)
  }

  @ViewBuilder
  private var tabsMenu: some View {
    ForEach(recentTabs) { tab in
      Button(tab.title, systemImage: tab.isPrivate ? "eyes" : "globe") { actions.selectTab(tab.id) }
    }
    Divider()
    Button(String(localized: "Close Tab"), systemImage: "xmark", role: .destructive, action: actions.closeTab)
  }

  private var addressCapsule: some View {
    HStack(spacing: 0) {
      Button(action: actions.editAddress) {
        Color.clear
          .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { labelSlot = $0 }
          .padding(.leading, BarLabel.barLeading)
          .frame(maxWidth: .infinity, minHeight: geometry.control)
          .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .accessibilityLabel(String(localized: "Address"))
      .accessibilityValue(page.spokenAddress)
      .accessibilityHint(String(localized: "Opens search with this page’s address. Touch and hold for link options."))
      .accessibilityAddTraits(page.isLoading ? .updatesFrequently : [])
      .accessibilityActions { addressAccessibilityActions }
      DownloadIndicator(downloads: downloads, size: .bar, accent: Color(rgb: lineColor), visible: fold == 0 && hiddenAnchor != .address, open: actions.openDownloads)
        .presentationSource(.downloads)
      Button(action: actions.pageMenu) {
        Image(systemName: "ellipsis")
          .font(.system(size: 23.3 * 0.72, weight: .medium))
          .frame(width: geometry.control, height: geometry.control)
          .contentShape(.rect)
      }
      .buttonStyle(.ardiaGlyphOnGlass)
      .presentationSource(.pageMenu)
      .accessibilityLabel(String(localized: "Page Menu"))
      .accessibilityShowsLargeContentViewer {
        Label(String(localized: "Page Menu"), systemImage: "ellipsis")
      }
    }
    .foregroundStyle(.primary)
  }

  private var addressShape: some View {
    let pillFrame = geometry.pill(width: pillWidth)
    let frame = fold == 1 ? pillFrame : geometry.address
    let height = fold == 1 ? BarGeometry.pillHeight : geometry.control
    return ZStack {
      addressCapsule
        .frame(width: geometry.address.width, height: geometry.control)
        .opacity(1 - fold)
        .allowsHitTesting(fold == 0)
        .accessibilityHidden(fold > 0)
      pillContent
        .opacity(fold)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
    .frame(width: frame.width, height: height)
    .overlay(alignment: .leading) { sharedLabel }
    .background { measuredLabel }
    .overlay(alignment: .bottom) { loadingLine }
    .clipShape(.capsule)
    .presentationSource(.reader)
    .handedOff(hiddenAnchor == .address)
    .materializedGlass(true, glass, in: .capsule, handedOff: hiddenAnchor == .address)
    .searchAnchor(.address, shape: .capsule, glyph: .host(page.barHost), tint: anchorTint)
    .modifier(MorphID(id: .address, namespace: morph))
    .contentShape(.contextMenuPreview, Capsule())
    .contextMenu { addressMenu }
    .frame(height: fold == 1 ? BarGeometry.pillHitHeight : geometry.control)
    .overlay {
      if fold == 1 {
        Button(action: actions.expand) {
          Color.clear.contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(String(localized: "Show Toolbar"))
        .accessibilityValue(page.spokenAddress)
        .accessibilityHint(String(localized: "Touch and hold for link options."))
      }
    }
    .position(x: frame.midX, y: frame.midY)
  }

  @ViewBuilder
  private var addressMenu: some View {
    if page.shareableURL != nil {
      Button(String(localized: "Copy Link"), systemImage: "link", action: actions.copyLink)
      Button(String(localized: "Share"), systemImage: "square.and.arrow.up", action: actions.share)
    }
    Button(String(localized: "Paste and Go"), systemImage: "doc.on.clipboard", action: actions.pasteAndGo)
    Divider()
    Button(String(localized: "Reload"), systemImage: "arrow.clockwise", action: actions.reload)
    Button(String(localized: "Page Menu"), systemImage: "ellipsis.circle", action: actions.pageMenu)
  }

  @ViewBuilder
  private var addressAccessibilityActions: some View {
    if page.shareableURL != nil {
      Button(String(localized: "Copy Link"), action: actions.copyLink)
    }
    Button(String(localized: "Paste and Go"), action: actions.pasteAndGo)
    Button(String(localized: "Reload"), action: actions.reload)
    Button(String(localized: "Page Menu"), action: actions.pageMenu)
  }

  private var plusButton: some View {
    Button(action: actions.newTabSearch) {
      Image(systemName: "plus")
        .font(.system(size: 18, weight: .medium))
        .frame(width: geometry.control, height: geometry.control)
        .opacity(1 - fold)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .roundMenuPreview()
    .contextMenu {
      if incognito {
        Button(String(localized: "New Tab"), systemImage: "plus") { actions.newTab(false) }
      }
      Button(String(localized: "New Incognito Tab"), systemImage: "eyes") { actions.newTab(true) }
    }
    .accessibilityLabel(incognito ? String(localized: "New Incognito Tab") : String(localized: "New Tab"))
    .accessibilityShowsLargeContentViewer {
      Label(incognito ? String(localized: "New Incognito Tab") : String(localized: "New Tab"), systemImage: "plus")
    }
    .accessibilityHint(String(localized: "Touch and hold for more options."))
  }

  private var loadingLine: some View {
    LoadingLine(
      tabKey: page.tabID,
      isLoading: page.isLoading,
      progress: page.progress,
      generation: page.loadGeneration,
      color: lineColor,
      reduceMotion: reduceMotion
    )
    .frame(height: 8)
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }

  @ViewBuilder
  private func leadingMark(size: CGFloat, lockSize: CGFloat) -> some View {
    if page.shownSecurity.isNotSecure {
      Image(systemName: "lock.open.fill")
        .font(.system(size: lockSize))
        .foregroundStyle(.red)
        .frame(width: lockSize + 4, height: size + 2)
        .accessibilityHidden(true)
    } else if !incognito {
      Favicon(image: nil, pageURL: page.url?.absoluteString, size: size)
    }
  }

  private func addressLabel<Host: View>(@ViewBuilder host: () -> Host) -> some View {
    HStack(spacing: 6) {
      if incognito {
        IncognitoEyes(size: IncognitoEyes.Size.bar)
          .foregroundStyle(.secondary)
          .frame(width: 28, height: 28)
      }
      leadingMark(size: FaviconSize.bar, lockSize: 14.72)
      host()
    }
    .foregroundStyle(.primary)
    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
  }

  private var sharedLabel: some View {
    addressLabel { HostText(host: page.barHost, font: .system(size: hostSize)) }
      .frame(width: fold == 1 ? labelWidth : labelSlot, alignment: .leading)
      .scaleEffect(fold == 1 ? BarLabel.pillScale : 1, anchor: .leading)
      .padding(.leading, fold == 1 ? BarLabel.pillLeading : BarLabel.barLeading)
      .allowsHitTesting(false)
      .accessibilityHidden(true)
  }

  private var measuredLabel: some View {
    addressLabel { Text(page.barHost).font(.system(size: hostSize)).lineLimit(1) }
      .fixedSize()
      .hidden()
      .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { labelWidth = $0 }
  }

  private var pillContent: some View {
    HStack(spacing: 6) {
      Color.clear.frame(width: labelWidth * BarLabel.pillScale, height: 1)
      DownloadIndicator(downloads: downloads, size: .pill, accent: Color(rgb: lineColor), visible: fold == 1 && hiddenAnchor != .address, open: actions.openDownloads)
    }
    .padding(.horizontal, BarLabel.pillLeading)
    .frame(height: BarGeometry.pillHeight)
    .fixedSize()
    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pillWidth = $0 }
    .foregroundStyle(.primary)
  }
}

private enum BarLabel {
  static let barLeading: CGFloat = 13
  static let pillLeading: CGFloat = 12
  static let pillScale: CGFloat = 13.5 / 15
}

private struct MorphID: ViewModifier {
  let id: SearchAnchorID
  let namespace: Namespace.ID?

  func body(content: Content) -> some View {
    if let namespace {
      content.glassEffectID(id.rawValue, in: namespace)
    } else {
      content
    }
  }
}

extension Color {
  init(rgb: RGB) {
    self = RGBA(rgb).color
  }
}

struct HostText: View {
  let host: String
  let font: Font

  var body: some View {
    let candidates = PageHost.fittingCandidates(host)
    ViewThatFits(in: .horizontal) {
      ForEach(candidates, id: \.self) { candidate in
        Text(candidate).font(font).lineLimit(1).fixedSize()
      }
      Text(candidates.last ?? host).font(font).lineLimit(1).truncationMode(.head)
    }
    .accessibilityLabel(host)
  }
}
#endif
