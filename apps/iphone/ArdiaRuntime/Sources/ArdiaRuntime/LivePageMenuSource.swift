import ArdiaCoreKit
import ArdiaDesign
import ArdiaShell
import Foundation
import Observation
import UIKit

@Observable
public final class LivePageMenuSource: PageMenuSource {
  @ObservationIgnored private weak var model: AppModel?
  @ObservationIgnored private let runtime: CoreRuntime
  @ObservationIgnored private let sync: SyncCoordinator
  @ObservationIgnored private let currentSpace: () -> String?

  public init(model: AppModel, runtime: CoreRuntime, sync: SyncCoordinator, currentSpace: @escaping () -> String?) {
    self.model = model
    self.runtime = runtime
    self.sync = sync
    self.currentSpace = currentSpace
  }

  private var exemptHosts: [String] {
    SettingsBridge.hosts(runtime.client?.settings.get(key: .blockingExemptHosts) ?? .unset)
  }

  private var pageSync: PageMenuSync {
    guard sync.isEnabled else { return .notPaired }
    let devices = (sync.view?.devices ?? []).filter { $0.canReceiveTabs && !$0.isCurrent }.map {
      SendDevice(id: $0.id, name: $0.name, kind: $0.kind == .mac ? .mac : .phone)
    }
    return .paired(devices: devices, isPinned: false)
  }

  public var facts: PageMenuFacts? {
    guard let model, let tab = model.selectedTab else { return nil }
    let info = model.pageCommands?.pageInfo
    let display = runtime.displayUrl(tab.url)
    let host = display.hostUnicode.isEmpty ? display.host : display.hostUnicode
    let isWeb = tab.url.hasPrefix("https://") || tab.url.hasPrefix("http://")
    return PageMenuFacts(
      url: info?.url?.absoluteString ?? tab.url,
      title: info?.title ?? tab.title,
      isWebPage: isWeb,
      isPrivate: tab.isPrivate,
      canGoBack: info?.canGoBack ?? false,
      canGoForward: info?.canGoForward ?? false,
      isLoading: info?.isLoading ?? false,
      blockersOn: !exemptHosts.contains(display.host),
      summarizeOffered: info?.canSummarize ?? false,
      canPrint: info?.canPrint ?? false,
      offersPasswords: false,
      sync: tab.isPrivate ? .notOffered : pageSync,
      site: SiteFacts(host: host, zoomPercent: info?.zoomPercent ?? 100, desktopSite: info?.isDesktopSite ?? false)
    )
  }

  public func perform(_ action: PageMenuAction) {
    guard let model else { return }
    let commands = model.pageCommands
    switch action {
    case .back: commands?.goBack()
    case .forward: commands?.goForward()
    case .reload: commands?.reload()
    case .stop: commands?.stop()
    case .reader: commands?.toggleReader()
    case .find: commands?.find()
    case .share: commands?.share()
    case .summarize: commands?.summarize()
    case .print: commands?.print()
    case .setDesktopSite(let on): commands?.setDesktopSite(on)
    case .setZoom(let percent):
      let current = commands?.pageInfo?.zoomPercent ?? 100
      commands?.zoom(percent == 100 ? .reset : percent > current ? .zoomIn : .zoomOut)
    case .editAddress:
      model.send(.openSearch(SearchSession(anchor: .address, query: model.selectedTab?.url ?? "", incognito: model.selectedTab?.isPrivate ?? false)))
    case .allSiteSettings:
      model.send(.present(.settings(page: "siteSettings")))
    case .copyLink:
      guard let tab = model.selectedTab, let url = URL(string: tab.url) else { return }
      UIPasteboard.general.url = url
      model.toasts.show(.copiedLink())
    case .send(let deviceID):
      guard let tab = model.selectedTab, !tab.isPrivate else { return }
      let profile = currentSpace() ?? sync.view?.profiles.first(where: \.isDefault)?.syncId ?? ""
      let sync = sync
      Task {
        let sent = await sync.send(url: tab.url, title: tab.title, to: deviceID, profile: profile)
        if !sent { model.toasts.show(Toast(key: "send-failed", title: "Ardia couldn’t send this page.", tone: .warning, outcome: .error)) }
      }
    case .setBlockers(let on):
      guard let tab = model.selectedTab, let client = runtime.client else { return }
      let host = runtime.displayUrl(tab.url).host
      guard !host.isEmpty else { return }
      var hosts = exemptHosts.filter { $0 != host }
      if !on { hosts.append(host) }
      try? client.settings.set(key: .blockingExemptHosts, value: SettingsBridge.hostsValue(hosts))
      commands?.reload()
    case .fillPassword:
      model.send(.present(.passwordsPicker))
    case .openInDefaultBrowser, .translate, .addToHomeScreen, .togglePin, .setNightShade, .revoke:
      break
    }
  }
}
