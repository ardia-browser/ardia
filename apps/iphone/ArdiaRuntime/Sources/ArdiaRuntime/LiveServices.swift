import ArdiaCoreKit
import ArdiaDeck
import ArdiaLibrary
import ArdiaSettings
import ArdiaShell
import ArdiaSystem
import ArdiaWeb
import CoreFoundation
import Foundation
import SwiftUI
import UIKit
import WidgetKit

public final class LiveServices {
  public let runtime: CoreRuntime
  public let paths: CorePaths
  public let sync: SyncCoordinator
  public let vault: LiveLoginVault
  public let settings: LiveSettings
  public let onboarding: LiveOnboardingSettings
  public let deckSource: LiveDeckSource
  public let library: LiveLibrarySource
  public let pageMenu: LivePageMenuSource
  public let sites: SiteStore
  public let nightShade: NightShadeController
  let rules: LiveContentRuleSource
  public private(set) var deck: DeckController?

  private weak var model: AppModel?
  private let web: WebSession
  private var started = false
  private var widgetWrite: Task<Void, Never>?
  private var widgetSnapshot: SystemSnapshot?
  private var reloadsAllWidgets = false
  private var recentTabsWatch: Task<Void, Never>?
  private var privateBrowsingWatch: Task<Void, Never>?

  static weak var current: LiveServices?

  public init(runtime: CoreRuntime, paths: CorePaths, model: AppModel, web: WebSession = .shared, deviceName: String, offersDefaultBrowser: Bool) {
    self.runtime = runtime
    self.paths = paths
    self.model = model
    self.web = web
    let sync = SyncCoordinator(runtime: runtime, paths: paths, deviceName: deviceName)
    let deckSource = LiveDeckSource(runtime: runtime, model: model)
    let currentSpace: () -> String? = { [weak deckSource] in deckSource?.snapshot.currentSpaceId }
    let vault = LiveLoginVault(sync: sync, currentSpace: currentSpace)
    self.sync = sync
    self.deckSource = deckSource
    self.vault = vault
    let sites = SiteStore()
    let nightShade = NightShadeController.live(sites: sites, runtime: runtime, web: web, model: model)
    self.sites = sites
    self.nightShade = nightShade
    let settings = LiveSettings(
      runtime: runtime, sync: sync, vault: vault, bundledLists: Self.bundledListIds(),
      offers: SettingsOffers(defaultBrowser: offersDefaultBrowser, isDefaultBrowser: model.openedAsDefaultBrowser), sites: sites)
    self.settings = settings
    rules = LiveContentRuleSource(
      runtime: runtime, bundledDirectory: Bundle.main.url(forResource: "ContentRules", withExtension: nil),
      lists: { [weak settings] in settings?.ruleInputs ?? [] },
      exemptHosts: { [weak settings] in settings?.trustedHosts ?? [] })
    onboarding = LiveOnboardingSettings(runtime: runtime, sync: sync, offersDefaultBrowser: offersDefaultBrowser)
    pageMenu = LivePageMenuSource(
      model: model, runtime: runtime, sync: sync, currentSpace: currentSpace, web: web, sites: sites, nightShade: nightShade,
      translation: TranslationPreferences(runtime: runtime))
    library = LiveLibrarySource(
      runtime: runtime,
      downloadsDirectory: DownloadCenter.standardDirectory(),
      actions: LibraryActions(
        cancelDownload: { [weak web] id in web?.downloads.cancel(activityID: id) },
        retryDownload: { [weak model] url in
          guard let model, let validated = try? model.core.validateExternalUrl(url.absoluteString, source: .typed) else { return }
          model.openPage(validated)
        },
        spaces: { [weak sync, weak deckSource] in
          guard let sync else { return SpacesState(sync: .off) }
          return ViewMapping.spaces(view: sync.view, health: sync.health, currentSpace: deckSource?.snapshot.currentSpaceId)
        }
      )
    )
    Self.current = self
  }

  public func makeDeck(app: AppModel) -> DeckController {
    let directory = web.snapshots.directory
    let thumbnails = TabThumbnails { id in TabSnapshotStore.file(for: id, in: directory) }
    let deck = DeckController(app: app, source: deckSource, thumbnails: thumbnails)
    self.deck = deck
    return deck
  }

  static func bundledListIds() -> [String] {
    guard let directory = Bundle.main.url(forResource: "ContentRules", withExtension: nil),
      let names = try? FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false))
    else { return [] }
    return names.filter { $0.hasSuffix(".rules") }.sorted().prefix(64).map { String($0.dropLast(6)) }
  }

  public func start() {
    guard !started else { return }
    started = true
    SyncBackground.coordinator = sync
    web.loginVault = vault
    web.sites = sites
    web.opensAppLinks = { [weak settings] in settings?.choice(.appLinks, as: AppLinks.self) == .app }
    web.blocker.source = rules
    settings.ruleCount = { [weak rules] id in rules?.ruleCount(for: id) }
    nightShade.watch(web)
    watchPrivateBrowsingEnd()
    watchRecentTabs()
    web.downloads.observer = DownloadRecorder(runtime: runtime, forwardingTo: web.downloads.observer)
    settings.hooks = SettingsHooks(
      refreshBlocking: { [weak web] in
        guard let web else { return }
        Task { await web.blocker.refresh(isPrivate: false) }
      },
      openPage: { [weak model] text in
        guard let model, let validated = try? model.core.validateExternalUrl(text, source: .typed) else { return }
        model.openPage(validated)
      },
      neverSavedCount: { [weak web] in web?.neverSave.origins.count ?? 0 },
      clearNeverSaved: {},
      exportTabs: { [weak model] in
        guard let model else { return }
        Self.share(text: model.tabs.tabs.filter { !$0.isPrivate && $0.hasPage }.map(\.url).joined(separator: "\n"))
      },
      nightShadeChanged: { [weak nightShade] in nightShade?.applyAll() }
    )
    sync.onViewChanged = { [weak self] view in
      self?.writeWidgets(view)
      self?.deck?.deck.refresh()
    }
    sync.onReceivedTabs = { [weak model] in model?.refreshTabs() }
    OutboxObserver.install { [weak model] in model?.ingestOutbox() }
    WidgetRefresh.install()
    Task {
      guard await runtime.openedClient() != nil else { return }
      await settings.start()
      if let model, onboarding.needsOnboarding, !model.shell.isOnboarding {
        model.send(.beginOnboarding)
      }
      await sync.start()
      SyncBackground.schedule()
    }
  }

  private func watchPrivateBrowsingEnd() {
    guard let model else { return }
    let web = web
    privateBrowsingWatch = Task {
      for await hasPrivate in Observations({ model.tabs.tabs.contains(where: \.isPrivate) }) where !hasPrivate {
        web.sync(with: model.tabs)
      }
    }
  }

  public func scenePhaseChanged(_ phase: ScenePhase) {
    switch phase {
    case .active:
      model?.ingestOutbox()
      sync.sceneBecameActive()
    case .background:
      sync.sceneEnteredBackground()
      SyncBackground.schedule()
    default:
      break
    }
  }

  private func writeWidgets(_ view: SyncView?) {
    var snapshot = ViewMapping.widgetSnapshot(view: view, currentSpace: deckSource.snapshot.currentSpaceId)
    snapshot.recentTabs = recentTabs
    write(snapshot, kinds: nil)
  }

  private var recentTabs: [SystemTab] {
    SystemTabCandidate.recentTabs(
      (model?.tabs.tabs ?? []).map { SystemTabCandidate(id: $0.id, title: $0.title, url: $0.url, isPrivate: $0.isPrivate, lastActiveMs: $0.lastActiveMs) })
  }

  private func watchRecentTabs() {
    guard let model else { return }
    recentTabsWatch = Task { [weak self] in
      for await _ in Observations({ model.tabs.tabs }) {
        try? await Task.sleep(for: .seconds(1))
        guard let self, !Task.isCancelled else { return }
        let recent = self.recentTabs
        var snapshot: SystemSnapshot
        if let current = self.widgetSnapshot {
          snapshot = current
        } else {
          let stored = await Self.load()
          snapshot = self.widgetSnapshot ?? stored
        }
        guard snapshot.recentTabs != recent else { continue }
        snapshot.recentTabs = recent
        self.write(snapshot, kinds: ["RecentTabs"])
      }
    }
  }

  private func write(_ snapshot: SystemSnapshot, kinds: [String]?) {
    widgetSnapshot = snapshot
    reloadsAllWidgets = reloadsAllWidgets || kinds == nil
    widgetWrite?.cancel()
    widgetWrite = Task {
      let saved = await Self.save(snapshot)
      guard saved, !Task.isCancelled else { return }
      if self.reloadsAllWidgets {
        self.reloadsAllWidgets = false
        WidgetCenter.shared.reloadAllTimelines()
      } else {
        kinds?.forEach { WidgetCenter.shared.reloadTimelines(ofKind: $0) }
      }
    }
  }

  @concurrent
  nonisolated static func load() async -> SystemSnapshot {
    SnapshotStore.shared?.load() ?? .empty
  }

  @concurrent
  nonisolated static func save(_ snapshot: SystemSnapshot) async -> Bool {
    SnapshotStore.shared?.save(snapshot) ?? false
  }

  static func share(text: String) {
    guard !text.isEmpty, let presenter = FolderPicker.topController() else { return }
    let controller = UIActivityViewController(activityItems: [text], applicationActivities: nil)
    controller.popoverPresentationController?.sourceView = presenter.view
    presenter.present(controller, animated: true)
  }
}

enum OutboxObserver {
  private static var installed = false
  static var handler: (() -> Void)?

  static func install(_ handler: @escaping () -> Void) {
    self.handler = handler
    guard !installed else { return }
    installed = true
    CFNotificationCenterAddObserver(
      CFNotificationCenterGetDarwinNotifyCenter(),
      nil,
      { _, _, _, _, _ in
        Task { @MainActor in OutboxObserver.handler?() }
      },
      AppGroup.outboxNotification as CFString,
      nil,
      .deliverImmediately
    )
  }
}
