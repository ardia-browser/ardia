import ArdiaCoreKit
import ArdiaSettings
import ArdiaShell
import Foundation
import Observation
import UIKit
import WebKit

public struct SettingsHooks {
  public var refreshBlocking: () -> Void
  public var openPage: (String) -> Void
  public var neverSavedCount: () -> Int
  public var clearNeverSaved: () -> Void
  public var exportTabs: () -> Void

  public init(
    refreshBlocking: @escaping () -> Void = {}, openPage: @escaping (String) -> Void = { _ in }, neverSavedCount: @escaping () -> Int = { 0 },
    clearNeverSaved: @escaping () -> Void = {}, exportTabs: @escaping () -> Void = {}
  ) {
    self.refreshBlocking = refreshBlocking
    self.openPage = openPage
    self.neverSavedCount = neverSavedCount
    self.clearNeverSaved = clearNeverSaved
    self.exportTabs = exportTabs
  }
}

@Observable
public final class LiveSettings: SettingsServices {
  public private(set) var values: [SettingsKey: SettingsValue] = [:]
  public private(set) var isBusy: Set<SettingsBusy> = []
  public private(set) var scanner = ScannerState.scanning
  public private(set) var lastError: String?
  public var offers: SettingsOffers

  @ObservationIgnored private let runtime: CoreRuntime
  @ObservationIgnored private let coordinator: SyncCoordinator
  @ObservationIgnored private let vault: LiveLoginVault
  @ObservationIgnored private let bundledLists: [String]
  @ObservationIgnored public var hooks = SettingsHooks()
  @ObservationIgnored private var keys: [SettingsKey: SettingKey] = [:]
  @ObservationIgnored private var events: Task<Void, Never>?

  public init(runtime: CoreRuntime, sync: SyncCoordinator, vault: LiveLoginVault, bundledLists: [String], offers: SettingsOffers) {
    self.runtime = runtime
    coordinator = sync
    self.vault = vault
    self.bundledLists = bundledLists
    self.offers = offers
  }

  public func start() async {
    guard await runtime.openedClient() != nil else { return }
    reload()
    let stream = runtime.mobileEvents()
    events?.cancel()
    events = Task { [weak self] in
      for await event in stream {
        guard let self else { return }
        if case .settingsChanged = event { self.reload() }
        if case .resync = event { self.reload() }
      }
    }
  }

  public func reload() {
    guard let settings = runtime.client?.settings else { return }
    if keys.isEmpty { keys = SettingsBridge.coreKeys(settings) }
    var next: [SettingsKey: SettingsValue] = [:]
    for (key, core) in keys { next[key] = SettingsBridge.appValue(settings.get(key: core), for: key) }
    if next != values { values = next }
  }

  public func value(_ key: SettingsKey) -> SettingsValue {
    values[key] ?? .unset
  }

  public func set(_ key: SettingsKey, to value: SettingsValue) {
    guard let client = runtime.client, let core = keys[key], let converted = SettingsBridge.coreValue(value, for: key) else { return }
    do {
      try client.settings.set(key: core, value: converted)
      values[key] = SettingsBridge.appValue(client.settings.get(key: core), for: key)
      lastError = nil
    } catch {
      lastError = UserMessage.text(for: CoreMapping.error(folding: error))
      return
    }
    switch key {
    case .searchEngine, .searchSuggestions: runtime.configureOmnibox(client, customEngines: runtime.syncView?.search?.customEngines ?? [])
    case .blockingAds, .blockingTrackers, .blockingCookieBanners: hooks.refreshBlocking()
    default: break
    }
  }

  private func raw(_ key: SettingKey) -> SettingValue {
    runtime.client?.settings.get(key: key) ?? .unset
  }

  private func setRaw(_ key: SettingKey, _ value: SettingValue) -> Bool {
    guard let client = runtime.client else { return false }
    return (try? client.settings.set(key: key, value: value)) != nil
  }

  public var sync: SyncSummary {
    let devices = (coordinator.view?.devices ?? []).filter { !$0.isCurrent }.map { device in
      SyncDeviceRow(
        id: device.id, name: device.name, kind: Self.kind(device),
        lastSeen: device.lastSeen.map { Date(unixMilliseconds: $0).formatted(.relative(presentation: .named)) })
    }
    return SyncSummary(
      isEnabled: coordinator.isEnabled,
      attention: Self.attention(coordinator.health),
      statusText: Self.status(coordinator.health, pending: coordinator.pending),
      hasOversized: false,
      deviceName: coordinator.deviceName,
      folderName: coordinator.pairing?.folderName,
      devices: devices,
      passwordsLeftOnPhone: false
    )
  }

  nonisolated static func kind(_ device: ViewDevice) -> SyncDeviceRow.Kind {
    switch device.kind {
    case .phone: .phone
    case .mac: ["iMac", "Mac Studio", "Mac mini", "Mac Pro"].contains { device.name.localizedCaseInsensitiveContains($0) } ? .desktop : .laptop
    }
  }

  nonisolated static func attention(_ health: SyncHealth) -> ArdiaSettings.SyncAttention {
    switch health {
    case .off, .ok, .connecting: .none
    case .offline: .stalled
    case .folderProblem, .chainMissing: .folder
    case .needsReset, .pairingLost: .reset
    }
  }

  nonisolated static func status(_ health: SyncHealth, pending: UInt64) -> String {
    switch health {
    case .off: ""
    case .connecting: String(localized: "Connecting…")
    case .ok(let at):
      if pending > 0 { String(localized: "Waiting to send \(pending) changes") }
      else if let at { String(localized: "Synced \(Date(unixMilliseconds: at).formatted(.relative(presentation: .named)))") }
      else { String(localized: "Synced") }
    case .offline: String(localized: "Waiting for iCloud Drive")
    case .folderProblem: String(localized: "Ardia can’t find the sync folder.")
    case .chainMissing: String(localized: "Your Mac hasn’t synced to this folder yet.")
    case .needsReset: String(localized: "Sync needs to be set up again.")
    case .pairingLost: String(localized: "Sync was turned off when Ardia updated. Connect again with the code from your Mac.")
    }
  }

  public var connect: ConnectProgress {
    ConnectProgress(phraseAdded: coordinator.phraseAdded, isConnecting: coordinator.isConnecting, folderProblem: coordinator.folderProblem)
  }

  public var passwords: PasswordsState {
    PasswordsState(
      supported: true, enabled: vault.enabled, count: vault.count, offerToSave: vault.offerToSave, neverSaved: hooks.neverSavedCount(),
      needsPasscode: vault.needsPasscode, lockUnavailable: false, saveFailed: vault.saveFailed, leftOnPhone: false)
  }

  private var selectedLists: [String] {
    SettingsBridge.ids(raw(.filterSelection)) ?? bundledLists
  }

  public var filterLists: [FilterListRow] {
    let selected = Set(selectedLists)
    return bundledLists.map { id in
      FilterListRow(id: id, title: Self.title(forList: id), group: String(localized: "Built-in Lists"), isOn: selected.contains(id), isDefault: true)
    }
  }

  nonisolated static func title(forList id: String) -> String {
    id.split(whereSeparator: { $0 == "-" || $0 == "_" }).map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined(separator: " ")
  }

  public var myFilters: String {
    if case .text(let text) = raw(.myFilters) { return text }
    return ""
  }

  public var trustedHosts: [String] { SettingsBridge.hosts(raw(.blockingExemptHosts)) }

  public var sitePermissions: [SitePermissionRow] { [] }

  public var engines: [SearchEngineRow] {
    runtime.client?.omnibox.engines().map { SearchEngineRow(id: $0.id, name: $0.name) } ?? []
  }

  public var syncedEngine: String? {
    guard let id = runtime.syncView?.search?.engineId else { return nil }
    return engines.first { $0.id == id }?.name
  }

  public var appIconName: String { UIApplication.shared.alternateIconName ?? String(localized: "Default") }

  public var appVersion: String {
    let info = Bundle.main.infoDictionary
    let version = info?["CFBundleShortVersionString"] as? String ?? "0"
    let build = info?["CFBundleVersion"] as? String ?? "0"
    return "\(version) (\(build))"
  }

  public func checkPhrase(_ text: String) -> PhraseStatus {
    let check = coordinator.checkPhrase(text)
    return PhraseStatus(
      wordCount: Int(check.wordCount), expectedWords: Int(check.expectedWords), unknownWordIndexes: check.unknownWordIndexes.map(Int.init),
      isValid: check.isValid)
  }

  public func run(_ command: SettingsCommand) async -> Bool {
    switch command {
    case .syncNow:
      return await busy(.syncing) {
        await self.coordinator.cycleNow()
        return true
      }
    case .stopSyncing:
      return await busy(.stopping) { await self.coordinator.stop() }
    case .removePasswordsFromPhone:
      return vault.removeFromPhone()
    case .chooseFolder:
      guard let url = await FolderPicker.choose() else { return false }
      return await busy(.connecting) { await self.coordinator.useFolder(url) }
    case .setDeviceName(let name):
      coordinator.setDeviceName(name)
      return true
    case .usePhrase(let phrase):
      return coordinator.usePhrase(phrase)
    case .scannedCode(let text):
      let accepted = coordinator.usePhrase(text)
      scanner = accepted ? .scanning : .rejected
      return accepted
    case .clearData(let choice, let range):
      return await busy(.clearing) { await self.clear(choice.effective(for: range), range: range) }
    case .updateLists:
      hooks.refreshBlocking()
      return true
    case .setList(let id, let on):
      var ids = selectedLists.filter { $0 != id }
      if on { ids.append(id) }
      let ok = setRaw(.filterSelection, SettingsBridge.hostsValue(ids))
      hooks.refreshBlocking()
      return ok
    case .addList, .removeList, .revoke:
      return false
    case .restoreDefaultLists:
      let ok = setRaw(.filterSelection, .unset)
      hooks.refreshBlocking()
      return ok
    case .setMyFilters(let text):
      let ok = setRaw(.myFilters, .text(String(text.prefix(1024 * 1024))))
      hooks.refreshBlocking()
      return ok
    case .untrust(let host):
      let ok = setRaw(.blockingExemptHosts, SettingsBridge.hostsValue(trustedHosts.filter { $0 != host }))
      hooks.refreshBlocking()
      return ok
    case .setPasswordsEnabled(let on):
      return vault.setEnabled(on)
    case .setOfferToSave(let on):
      return vault.setOfferToSave(on)
    case .clearNeverSaved:
      hooks.clearNeverSaved()
      return true
    case .exportTabs:
      hooks.exportTabs()
      return true
    case .openDefaultBrowserSettings:
      guard let url = URL(string: UIApplication.openDefaultApplicationsSettingsURLString) else { return false }
      return await UIApplication.shared.open(url)
    case .setAppIcon(let name):
      guard UIApplication.shared.supportsAlternateIcons else { return false }
      return (try? await UIApplication.shared.setAlternateIconName(name)) != nil
    case .openInNewTab(let url):
      hooks.openPage(url)
      return true
    case .setUpAgain:
      return true
    }
  }

  private func busy(_ kind: SettingsBusy, _ work: () async -> Bool) async -> Bool {
    isBusy.insert(kind)
    defer { isBusy.remove(kind) }
    return await work()
  }

  private func clear(_ choice: ClearChoice, range: ClearRange) async -> Bool {
    guard let client = await runtime.openedClient() else { return false }
    let since = range.since(now: .now)
    var ok = true
    if choice.history {
      do {
        if let since {
          _ = try await client.history.deleteRange(fromMs: since.unixMilliseconds, toMs: Date.now.unixMilliseconds + 60_000)
        } else {
          _ = try await client.history.clear()
        }
      } catch {
        ok = false
      }
    }
    if choice.archive { ok = (try? runtime.applyMobile(.clearArchive)) != nil && ok }
    var types: Set<String> = []
    if choice.cache { types.formUnion([WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeFetchCache]) }
    if choice.cookies { types.formUnion(WKWebsiteDataStore.allWebsiteDataTypes().subtracting([WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache])) }
    if !types.isEmpty {
      await WKWebsiteDataStore.default().removeData(ofTypes: types, modifiedSince: since ?? .distantPast)
    }
    return ok
  }
}
