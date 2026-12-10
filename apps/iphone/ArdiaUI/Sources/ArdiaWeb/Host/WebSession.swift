#if canImport(UIKit) && canImport(WebKit)
import ArdiaDesign
import ArdiaShell
import Foundation
import Observation
import UIKit
import WebKit

@Observable
public final class WebSession {
  public static let applicationName = "Version/26.0 Mobile/15E148 Safari/604.1"
  public static let shared = WebSession()
  public static let loadedLimit = 6

  public let snapshots: TabSnapshotStore
  public let downloads: DownloadCenter
  public private(set) var liveTabID: String?
  public private(set) var revision = 0

  @ObservationIgnored public let blocker: ContentBlocker
  @ObservationIgnored let sessions: SessionStateStore
  @ObservationIgnored public private(set) var certificateExceptions = CertificateExceptions()
  @ObservationIgnored public var haptics: Haptics?
  @ObservationIgnored public var isInspectable = false
  @ObservationIgnored weak var model: AppModel?
  @ObservationIgnored private var tabs: [String: WebTab] = [:]
  @ObservationIgnored private var privateStore: WKWebsiteDataStore?
  @ObservationIgnored private var nowPlaying: NowPlayingBridge?

  public init(
    snapshots: TabSnapshotStore = TabSnapshotStore(),
    downloads: DownloadCenter = DownloadCenter(),
    sessions: SessionStateStore = .standard(),
    blocker: ContentBlocker = ContentBlocker()
  ) {
    self.snapshots = snapshots
    self.downloads = downloads
    self.sessions = sessions
    self.blocker = blocker
    downloads.onFailure = { [weak self] name, reason in
      self?.model?.toasts.show(.downloadFailed(file: name, detail: reason.detail))
    }
  }

  public func attach(_ model: AppModel) {
    guard self.model !== model else { return }
    self.model = model
    haptics = model.haptics
    model.selectedTabLoader = { [weak self, weak model] validated in
      guard let self, let model, let selected = model.selectedTab, let url = NavigationPolicy.pageLink(validated.url) else { return false }
      self.tab(for: selected).load(url)
      return true
    }
    nowPlaying = NowPlayingBridge(session: self)
    Task { await blocker.refresh(isPrivate: false) }
  }

  public func tab(for core: CoreTab) -> WebTab {
    if let existing = tabs[core.id] { return existing }
    let url = NavigationPolicy.pageLink(core.url)
    let saved = core.isPrivate ? nil : sessions.load(core.id)
    let tab = WebTab(id: core.id, isPrivate: core.isPrivate, url: url, title: core.title, savedState: saved, session: self)
    tabs[core.id] = tab
    return tab
  }

  public func existingTab(_ id: String) -> WebTab? { tabs[id] }

  public var liveTab: WebTab? { liveTabID.flatMap { tabs[$0] } }

  @discardableResult
  public func show(_ core: CoreTab) -> WebTab {
    let next = tab(for: core)
    if liveTabID != core.id {
      liveTab?.park()
      liveTabID = core.id
    }
    next.makeLive()
    enforceLoadedLimit()
    revision &+= 1
    return next
  }

  public func parkLive() {
    liveTab?.park()
  }

  public func sync(with snapshot: CoreTabsSnapshot) {
    let alive = Set(snapshot.tabs.map(\.id))
    for (id, tab) in tabs where !alive.contains(id) {
      tab.discard()
      tabs[id] = nil
      snapshots.remove(id)
      sessions.remove(id)
      if liveTabID == id { liveTabID = nil }
    }
    if !snapshot.tabs.contains(where: \.isPrivate) { endPrivateSession() }
    sessions.prune(keeping: Set(snapshot.tabs.filter { !$0.isPrivate }.map(\.id)))
  }

  public func didReceiveMemoryWarning() {
    for tab in tabs.values where tab.id != liveTabID && tab.webView != nil {
      tab.unload()
    }
    snapshots.trimMemory(keeping: Set([liveTabID].compactMap(\.self)))
  }

  public func sceneDidEnterBackground() {
    for tab in tabs.values { tab.saveState() }
    liveTab?.captureSnapshot()
  }

  public func setInsets(top: CGFloat, bottom: CGFloat) {
    liveTab?.setInsets(top: top, bottom: bottom)
  }

  func configuration(isPrivate: Bool) -> WKWebViewConfiguration {
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = isPrivate ? privateDataStore() : .default()
    configuration.userContentController = WKUserContentController()
    configuration.applicationNameForUserAgent = Self.applicationName
    configuration.defaultWebpagePreferences.preferredContentMode = .mobile
    configuration.defaultWebpagePreferences.allowsContentJavaScript = true
    configuration.allowsInlineMediaPlayback = true
    configuration.allowsPictureInPictureMediaPlayback = true
    configuration.allowsAirPlayForMediaPlayback = true
    configuration.mediaTypesRequiringUserActionForPlayback = .audio
    configuration.upgradeKnownHostsToHTTPS = true
    configuration.preferences.isFraudulentWebsiteWarningEnabled = true
    configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
    configuration.preferences.isElementFullscreenEnabled = true
    configuration.dataDetectorTypes = [.phoneNumber, .address, .calendarEvent, .trackingNumber, .flightNumber]
    return configuration
  }

  private func privateDataStore() -> WKWebsiteDataStore {
    if let privateStore { return privateStore }
    let store = WKWebsiteDataStore.nonPersistent()
    privateStore = store
    return store
  }

  private func endPrivateSession() {
    guard privateStore != nil else { return }
    privateStore = nil
    certificateExceptions.forgetPrivate()
    snapshots.forgetPrivate()
    downloads.forgetPrivate()
  }

  private func enforceLoadedLimit() {
    let loaded = tabs.values.filter { $0.webView != nil && $0.id != liveTabID }.sorted { $0.lastShown < $1.lastShown }
    let excess = loaded.count - (Self.loadedLimit - 1)
    guard excess > 0 else { return }
    for tab in loaded.prefix(excess) { tab.unload() }
  }

  func allowCertificate(_ site: UntrustedSite, isPrivate: Bool) {
    certificateExceptions.allow(site, isPrivate: isPrivate)
  }

  func pageMoved(_ tab: WebTab) {
    if tab.id == liveTabID { revision &+= 1 }
  }

  func pageCommitted(_ tab: WebTab) {
    if tab.id == liveTabID { revision &+= 1 }
  }

  func mediaChanged(_ tab: WebTab) {
    nowPlaying?.update()
  }

  var playingTab: WebTab? {
    tabs.values.filter { !$0.isPrivate && $0.state.media?.state == .playing }.max { $0.lastShown < $1.lastShown }
  }

  func openInNewTab(_ url: URL, from tab: WebTab, background: Bool) {
    guard let model, NavigationPolicy.isWebPage(url) else { return }
    do {
      let validated = try model.core.validateExternalUrl(url.absoluteString, source: .sync)
      let previous = model.selectedTab?.id
      model.openPage(validated, isPrivate: tab.isPrivate)
      if background, let previous { model.selectTab(id: previous) }
    } catch {
      model.toasts.show(.noAppCanOpen())
    }
  }

  func closeRequested(_ tab: WebTab) {
    model?.closeTab(id: tab.id)
  }

  func openExternal(_ url: URL) {
    UIApplication.shared.open(url, options: [:]) { [weak self] opened in
      if !opened { self?.model?.toasts.show(.noAppCanOpen()) }
    }
  }

  func copyLink(_ url: URL) {
    UIPasteboard.general.url = url
    model?.toasts.show(.copiedLink())
  }

  func share(_ url: URL) {
    model?.send(.present(.share(url: url.absoluteString)))
  }
}
#endif
