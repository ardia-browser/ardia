import AppIntents
import ArdiaShell
import ArdiaSystem
import Foundation

#if os(iOS)
  import UIKit
#endif

public nonisolated enum MacSendFailure: Error, Hashable, CustomLocalizedStringResourceConvertible {
  case notPaired
  case spaceGone
  case noPage
  case notQueued
  case outboxFull
  case noTabs
  case tooManyTabs

  public var localizedStringResource: LocalizedStringResource {
    switch self {
    case .notPaired: "Sync with your Mac in Ardia to send pages to it."
    case .spaceGone: "That Space isn’t on your Mac anymore."
    case .noPage: "Choose a page to send."
    case .notQueued: "Ardia couldn’t send this page. Try again."
    case .outboxFull: "Too many pages are waiting. Open Ardia, then try again."
    case .noTabs: "Choose tabs to send."
    case .tooManyTabs: "Choose up to \(MacSend.mostTabs) tabs."
    }
  }
}

public nonisolated struct MacSendReceipt: Hashable, Sendable {
  public let target: MacSendTarget
  public let isWaiting: Bool
  public var count = 1
}

public nonisolated struct MacSendPage: Hashable, Sendable {
  public let url: String
  public let title: String

  public init(url: String, title: String) {
    self.url = url
    self.title = title
  }
}

public final class MacSend {
  public static let shared = MacSend()

  public var outbox: (any OutboxWriter)? {
    didSet { watchActivation() }
  }

  let recents: any ShareRecentsStore
  let snapshot: @Sendable () async -> SystemSnapshot
  let unlocked: @MainActor () -> Bool
  let validate: @MainActor (String) -> String?
  let currentPage: @MainActor () -> MacSendPage?
  let openTabs: @MainActor () -> [IntentTab]
  let signal: () -> Void
  let nowMs: () -> Int64
  let donations: any UserDefaultsBox
  private var activation: (any NSObjectProtocol)?

  init(
    outbox: (any OutboxWriter)? = nil,
    recents: any ShareRecentsStore = DefaultsShareRecentsStore(suiteName: AppGroup.identifier),
    snapshot: @escaping @Sendable () async -> SystemSnapshot = MacSend.storedSnapshot,
    unlocked: @escaping @MainActor () -> Bool = MacSend.isProtectedDataAvailable,
    validate: @escaping @MainActor (String) -> String? = MacSend.validateInApp,
    currentPage: @escaping @MainActor () -> MacSendPage? = MacSend.visiblePage,
    openTabs: @escaping @MainActor () -> [IntentTab] = { SystemLinkCenter.shared.openTabs() },
    signal: @escaping () -> Void = OutboxSignal.post,
    nowMs: @escaping () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
    donations: any UserDefaultsBox = StandardDefaultsBox()
  ) {
    self.outbox = outbox
    self.recents = recents
    self.snapshot = snapshot
    self.unlocked = unlocked
    self.validate = validate
    self.currentPage = currentPage
    self.openTabs = openTabs
    self.signal = signal
    self.nowMs = nowMs
    self.donations = donations
  }

  public var revealsSpaces: Bool { unlocked() }

  public func options() async -> [MacSpaceOption] {
    let recents = recents
    let stored = await snapshot()
    return MacSpaceChoice.options(in: stored, recents: recents.load())
  }

  func page(for url: URL?) throws(MacSendFailure) -> MacSendPage {
    guard let url else {
      guard let visible = currentPage() else { throw .noPage }
      return visible
    }
    guard let clean = try? IntentInput.webURL(url), let checked = validate(clean) else { throw .noPage }
    if let visible = currentPage(), visible.url == checked { return visible }
    return MacSendPage(url: checked, title: WebLink.host(of: checked) ?? checked)
  }

  nonisolated static let mostTabs = 50

  func pages(for tabIDs: [String]) throws(MacSendFailure) -> [MacSendPage] {
    guard tabIDs.count <= Self.mostTabs else { throw .tooManyTabs }
    let open = Dictionary(openTabs().map { ($0.id.lowercased(), $0) }, uniquingKeysWith: { first, _ in first })
    var seen = Set<String>()
    let pages = tabIDs.compactMap { id -> MacSendPage? in
      guard let clean = IntentInput.tabID(id), let tab = open[clean], let url = WebLink.clean(tab.url).flatMap(validate),
        seen.insert(url).inserted
      else { return nil }
      return MacSendPage(url: url, title: tab.displayTitle)
    }
    guard !pages.isEmpty else { throw .noTabs }
    return pages
  }

  func sendAll(_ pages: [MacSendPage], spaceID: String?) async throws(MacSendFailure) -> MacSendReceipt {
    guard let outbox else { throw .notQueued }
    let (target, current) = try await target(spaceID: spaceID)
    let requests = pages.map {
      OutboxRequest.sendToMac(url: $0.url, title: LinkRules.title($0.title), deviceId: target.mac.id, spaceId: target.space?.id)
    }
    let at = nowMs()
    let key = ShareRecents.key(url: pages.map(\.url).joined(separator: " "), macId: target.mac.id, spaceId: target.space?.id)
    if !current.isRepeat(key, nowMs: at) {
      switch await Self.enqueueAll(requests, in: outbox) {
      case .full?: throw .outboxFull
      case .some: throw .notQueued
      case nil: signal()
      }
    }
    recents.save(current.noting(spaceId: target.space?.id, macId: target.mac.id, key: key, atMs: at))
    return MacSendReceipt(target: target, isWaiting: ShareTargets.isOffline(target.mac, nowMs: at), count: pages.count)
  }

  private func target(spaceID: String?) async throws(MacSendFailure) -> (MacSendTarget, ShareRecents) {
    let stored = await snapshot()
    let current = recents.load()
    guard let target = MacSpaceChoice.target(spaceID: spaceID, in: stored, recents: current) else {
      throw spaceID == nil || ShareTargets.macs(in: stored).isEmpty ? .notPaired : .spaceGone
    }
    return (target, current)
  }

  func send(_ page: MacSendPage, spaceID: String?) async throws(MacSendFailure) -> MacSendReceipt {
    guard let outbox else { throw .notQueued }
    let (target, current) = try await target(spaceID: spaceID)
    let request = OutboxRequest.sendToMac(url: page.url, title: LinkRules.title(page.title), deviceId: target.mac.id, spaceId: target.space?.id)
    let at = nowMs()
    let key = ShareRecents.key(url: page.url, macId: target.mac.id, spaceId: target.space?.id)
    if !current.isRepeat(key, nowMs: at) {
      switch await Self.enqueue(request, in: outbox) {
      case .full?: throw .outboxFull
      case .some: throw .notQueued
      case nil: signal()
      }
    }
    recents.save(current.noting(spaceId: target.space?.id, macId: target.mac.id, key: key, atMs: at))
    donations.set(at, forKey: Self.donatedKey)
    return MacSendReceipt(target: target, isWaiting: ShareTargets.isOffline(target.mac, nowMs: at))
  }

  @concurrent
  static func enqueue(_ request: OutboxRequest, in outbox: any OutboxWriter) async -> OutboxFailure? {
    do {
      try outbox.enqueue(request)
      return nil
    } catch {
      return error
    }
  }

  @concurrent
  static func enqueueAll(_ requests: [OutboxRequest], in outbox: any OutboxWriter) async -> OutboxFailure? {
    do {
      try outbox.enqueueAll(requests)
      return nil
    } catch {
      return error
    }
  }

  static let donatedKey = "macSend.donatedMs"

  func intentForLatestShare() async -> SendToMacIntent? {
    guard let last = MacSpaceChoice.lastSend(in: recents.load()), last.atMs > donations.int64(forKey: Self.donatedKey),
      let url = URL(string: last.url), WebLink.clean(last.url) != nil
    else { return nil }
    donations.set(last.atMs, forKey: Self.donatedKey)
    let space = await options().first { $0.id == last.spaceId }.map(MacSpaceEntity.init)
    return SendToMacIntent(page: url, space: space)
  }

  func donateLatestShare() async {
    guard revealsSpaces, let intent = await intentForLatestShare() else { return }
    _ = try? await IntentDonationManager.shared.donate(intent: intent)
  }

  private func watchActivation() {
    #if os(iOS)
      guard activation == nil, outbox != nil else { return }
      activation = NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
        Task { @MainActor in await MacSend.shared.donateLatestShare() }
      }
    #endif
  }

  @concurrent
  public static func storedSnapshot() async -> SystemSnapshot {
    SnapshotStore.shared?.load() ?? .empty
  }

  public static func isProtectedDataAvailable() -> Bool {
    #if os(iOS)
      UIApplication.shared.isProtectedDataAvailable
    #else
      true
    #endif
  }

  static func validateInApp(_ text: String) -> String? {
    guard let integration = SystemIntegration.current else { return nil }
    return try? integration.validated(text: text).url
  }

  static func visiblePage() -> MacSendPage? {
    #if os(iOS)
      guard UIApplication.shared.applicationState == .active else { return nil }
    #endif
    guard let model = SystemIntegration.current?.model, let tab = model.selectedTab, !tab.isPrivate, !model.isIncognito, tab.hasPage,
      let url = WebLink.clean(tab.url)
    else { return nil }
    return MacSendPage(url: url, title: tab.title.isEmpty ? WebLink.host(of: url) ?? url : tab.title)
  }
}

public nonisolated protocol UserDefaultsBox: Sendable {
  func int64(forKey key: String) -> Int64
  func set(_ value: Int64, forKey key: String)
}

nonisolated struct StandardDefaultsBox: UserDefaultsBox {
  func int64(forKey key: String) -> Int64 { Int64(UserDefaults.standard.double(forKey: key)) }
  func set(_ value: Int64, forKey key: String) { UserDefaults.standard.set(Double(value), forKey: key) }
}
