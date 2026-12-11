import ArdiaCoreKit
import ArdiaShell
import ArdiaSystem
import Foundation
import Observation
import os

nonisolated public enum SyncHealth: Hashable, Sendable {
  case off
  case connecting
  case ok(syncedAtMs: Int64?)
  case offline
  case folderProblem
  case needsReset
  case chainMissing
  case pairingLost
}

@Observable
public final class SyncCoordinator {
  public static let refreshTaskIdentifier = "com.ardia.browser.ios.sync"
  public static let foregroundInterval = Duration.seconds(60)
  static let log = Logger(subsystem: "com.ardia.browser.ios", category: "sync")

  public private(set) var pairing: SyncPairing?
  public private(set) var health = SyncHealth.off
  public private(set) var view: SyncView?
  public private(set) var pending: UInt64 = 0
  public private(set) var isCycling = false
  public private(set) var isStopping = false
  public private(set) var isConnecting = false
  public private(set) var phraseAdded = false
  public private(set) var folderProblem: String?
  public private(set) var lastSyncedAtMs: Int64?

  @ObservationIgnored let runtime: CoreRuntime
  @ObservationIgnored let paths: CorePaths
  @ObservationIgnored let pairingStore: SyncPairingStore
  @ObservationIgnored let defaultDeviceName: String
  @ObservationIgnored var session: SyncClient?
  @ObservationIgnored private var folder: CoordinatedSyncFolder?
  @ObservationIgnored private var pendingEntropy: Data?
  @ObservationIgnored private var cycleTask: Task<Void, Never>?
  @ObservationIgnored private var cycleAgain = false
  @ObservationIgnored private var lastCycleSucceeded = false
  @ObservationIgnored private var starting: Task<Void, Never>?
  @ObservationIgnored private var foregroundTimer: Task<Void, Never>?
  @ObservationIgnored private var fetchedDue: [String] = []
  @ObservationIgnored private var events: Task<Void, Never>?
  @ObservationIgnored public var onViewChanged: ((SyncView?) -> Void)?
  @ObservationIgnored public var onReceivedTabs: (([ReceivedTabNotice]) -> Void)?

  public init(runtime: CoreRuntime, paths: CorePaths, deviceName: String) {
    self.runtime = runtime
    self.paths = paths
    pairingStore = SyncPairingStore(directory: paths.sync)
    defaultDeviceName = SyncPairing.cleanDeviceName(deviceName)
    runtime.setSyncCycle { [weak self] in await self?.cycleNow() }
  }

  public var isEnabled: Bool { pairing != nil }
  public var deviceName: String { pairing?.deviceName ?? defaultDeviceName }

  public func start() async {
    if let starting { return await starting.value }
    let task = Task { await self.performStart() }
    starting = task
    await task.value
    if session == nil { starting = nil }
  }

  public func backgroundRefresh(deadline: Duration) async -> Bool {
    guard await runtime.openedClient() != nil, !Task.isCancelled else { return false }
    if session == nil { await start() }
    guard session != nil, !Task.isCancelled else { return false }
    return await cycleNow(deadline: deadline)
  }

  private func performStart() async {
    events?.cancel()
    let stream = runtime.mobileEvents()
    events = Task { [weak self] in
      for await event in stream {
        guard let self else { return }
        self.handle(event)
      }
    }
    guard let pairing = loadPairing() else { return }
    self.pairing = pairing
    health = .connecting
    let entropy: Data
    do {
      entropy = try KeychainItem.syncEntropy(deviceId: pairing.deviceId).read()
    } catch .unavailable {
      health = .offline
      return
    } catch {
      health = .needsReset
      return
    }
    guard let folderURL = resolveFolder(pairing) else {
      health = .folderProblem
      return
    }
    await begin(pairing: self.pairing ?? pairing, entropy: entropy, folderURL: folderURL)
  }

  private func loadPairing() -> SyncPairing? {
    if let pairing = pairingStore.load() { return pairing }
    let outcome = LegacySyncPairing.migrate(directory: paths.sync, defaultDeviceName: defaultDeviceName) { deviceId throws(KeychainProblem) in
      try KeychainItem.syncEntropy(deviceId: deviceId).read()
    }
    switch outcome {
    case .migrated(let pairing):
      return pairing
    case .later:
      health = .offline
    case .lost:
      health = .pairingLost
    case .nothing:
      health = LegacySyncPairing.retiring(directory: paths.sync).isEmpty ? .off : .pairingLost
    }
    return nil
  }

  private func resolveFolder(_ pairing: SyncPairing) -> URL? {
    var stale = false
    guard let url = try? URL(resolvingBookmarkData: pairing.folderBookmark, options: [.withoutUI], relativeTo: nil, bookmarkDataIsStale: &stale) else {
      return nil
    }
    if stale, url.startAccessingSecurityScopedResource() {
      defer { url.stopAccessingSecurityScopedResource() }
      if let fresh = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
        var updated = pairing
        updated.folderBookmark = fresh
        try? pairingStore.save(updated)
        self.pairing = updated
      }
    }
    if pairing.folderIdentity.isEmpty, var updated = self.pairing {
      updated.folderIdentity = LegacySyncPairing.expoIdentity(scope: url, subfolder: pairing.folderSubfolder)
      try? pairingStore.save(updated)
      self.pairing = updated
    }
    return url
  }

  private func begin(pairing: SyncPairing, entropy: Data, folderURL: URL) async {
    guard let client = await runtime.openedClient() else {
      health = .offline
      return
    }
    let folder = CoordinatedSyncFolder(root: folderURL, subfolder: pairing.folderSubfolder)
    let store = ProtectedLocalStore(directory: paths.sync)
    do {
      let started = try await client.startSync(
        SyncStart(deviceId: pairing.deviceId, entropy: entropy, folderIdentity: pairing.folderIdentity, chainSeen: pairing.chainSeen),
        folder: folder,
        store: store
      )
      self.session = started.client
      self.folder = folder
      if case .read(let snapshot) = started.cached {
        apply(view: snapshot.view, syncedAtMs: snapshot.syncedAtMs)
      }
      health = .ok(syncedAtMs: lastSyncedAtMs)
      await cycleNow()
    } catch {
      Self.log.error("sync.start \(String(describing: CoreMapping.error(error)), privacy: .public)")
      health = .offline
    }
  }

  public func sceneBecameActive() {
    Task { await cycleNow() }
    foregroundTimer?.cancel()
    foregroundTimer = Task { [weak self] in
      while !Task.isCancelled {
        try? await Task.sleep(for: Self.foregroundInterval)
        guard !Task.isCancelled else { return }
        await self?.cycleNow()
      }
    }
  }

  public func sceneEnteredBackground() {
    foregroundTimer?.cancel()
    foregroundTimer = nil
  }

  public func cancelCycle() {
    session?.session.cancel()
    cycleTask?.cancel()
  }

  @discardableResult
  public func cycleNow(deadline: Duration? = nil) async -> Bool {
    guard session != nil else { return false }
    if let running = cycleTask {
      cycleAgain = true
      await running.value
      return lastCycleSucceeded
    }
    let task = Task { [weak self] in
      guard let self else { return }
      repeat {
        self.cycleAgain = false
        await self.runCycle(deadline: deadline)
      } while self.cycleAgain && !Task.isCancelled
    }
    cycleTask = task
    await task.value
    cycleTask = nil
    return lastCycleSucceeded
  }

  private func runCycle(deadline: Duration?) async {
    lastCycleSucceeded = false
    guard let session, let client = runtime.client else { return }
    isCycling = true
    defer { isCycling = false }
    let due = fetchedDue
    let local = await LocalBrowsingBuilder.build(client: client, deviceName: deviceName, fetchedDue: due)
    do {
      let cycle = try await session.cycle(local, deadline: deadline)
      fetchedDue = cycle.visitsDue
      pending = cycle.pending
      if cycle.chainSeen, var pairing, !pairing.chainSeen {
        pairing.chainSeen = true
        try? pairingStore.save(pairing)
        self.pairing = pairing
      }
      if let snapshot = cycle.snapshot { apply(view: snapshot.view, syncedAtMs: snapshot.syncedAtMs) }
      switch cycle.status {
      case .ok:
        lastSyncedAtMs = Date().unixMilliseconds
        health = .ok(syncedAtMs: lastSyncedAtMs)
        lastCycleSucceeded = true
      case .missing: health = .chainMissing
      case .unavailable: health = .offline
      }
      await open(received: cycle.received, session: session, client: client)
      await remove(cycle.historyRemoved, session: session, client: client)
    } catch {
      switch CoreMapping.error(error) {
      case .sync(.damaged): health = .needsReset
      case .sync(.folderUnreadable): health = .folderProblem
      case .cancelled: break
      default: health = .offline
      }
    }
  }

  private func open(received: [ReceivedTab], session: SyncClient, client: CoreClient) async {
    guard !received.isEmpty else { return }
    var opened: [ReceivedTab] = []
    var notices: [ReceivedTabNotice] = []
    for tab in received.prefix(64) {
      guard let validated = try? runtime.validateExternalUrl(tab.url, source: .sync), validated.kind == .web else {
        opened.append(tab)
        continue
      }
      let title = cleanTitle(title: tab.title)
      let spaceId = tab.profileSyncId.isEmpty ? nil : tab.profileSyncId
      let request = OpenRequest(
        url: validated.url, title: title, origin: .sent, isPrivate: false, after: nil, selecting: false,
        spaceId: spaceId, received: Received(key: tab.key, fromDevice: tab.fromDevice), pinnedKey: nil)
      if (try? runtime.applyMobile(.open(request: request))) != nil {
        opened.append(tab)
        notices.append(ReceivedTabNotice(title: title, url: validated.url, device: tab.fromDevice, deviceID: tab.fromDeviceId, spaceID: spaceId))
      }
    }
    try? await session.acknowledge(opened)
    onReceivedTabs?(notices)
  }

  private func remove(_ removals: [HistoryRemoval], session: SyncClient, client: CoreClient) async {
    guard !removals.isEmpty else { return }
    for removal in removals {
      let scope: HistoryScope = removal.profileSyncId.map { .space(id: $0) } ?? .everywhere
      _ = try? await client.history.deleteUrls(urls: removal.urls, scope: scope)
      if removal.includesUnassigned, removal.profileSyncId != nil {
        _ = try? await client.history.deleteUrls(urls: removal.urls, scope: .noSpace)
      }
    }
    try? await session.acknowledgeRemovals(removals)
  }

  private func apply(view: SyncView, syncedAtMs: Int64?) {
    self.view = view
    if let syncedAtMs { lastSyncedAtMs = syncedAtMs }
    runtime.setSyncView(view)
    onViewChanged?(view)
  }

  private func handle(_ event: MobileEvent) {
    switch event {
    case .syncNeedsAttention(.stateUnreadable): health = .needsReset
    case .syncNeedsAttention(.chainMissing): health = .chainMissing
    case .syncStatusChanged(let status, _, let pending):
      self.pending = pending
      if status == .unavailable, case .ok = health { health = .offline }
    default: break
    }
  }

  public func checkPhrase(_ text: String) -> PhraseCheck {
    let words = text.prefix(1024).split(whereSeparator: \.isWhitespace).prefix(64).map(String.init)
    return phraseCheck(words: words)
  }

  @discardableResult
  public func usePhrase(_ text: String) -> Bool {
    guard checkPhrase(text).isValid, let entropy = try? syncEntropyOf(phrase: String(text.prefix(1024))) else {
      return false
    }
    pendingEntropy = entropy
    phraseAdded = true
    folderProblem = nil
    return true
  }

  public func useFolder(_ url: URL) async -> Bool {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    guard let bookmark = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) else {
      folderProblem = String(localized: "Ardia can’t keep access to this folder. Choose another.")
      return false
    }
    if let pairing, let session {
      return await changeFolder(to: url, bookmark: bookmark, pairing: pairing, session: session)
    }
    if let pairing, let entropy = try? KeychainItem.syncEntropy(deviceId: pairing.deviceId).read() {
      return await reconnect(to: url, bookmark: bookmark, pairing: pairing, entropy: entropy)
    }
    guard let entropy = pendingEntropy else {
      folderProblem = String(localized: "Add the code from your Mac first.")
      return false
    }
    isConnecting = true
    defer { isConnecting = false }
    let check = await Self.check(entropy: entropy, folder: url)
    switch check {
    case .matches, .noSyncData:
      break
    case .mismatch:
      folderProblem = String(localized: "This folder belongs to a different recovery phrase.")
      return false
    case .unavailable:
      folderProblem = String(localized: "Ardia can’t read this folder. Make sure it’s downloaded in Files.")
      return false
    }
    do {
      let deviceId = try syncNewDeviceId()
      try KeychainItem.syncEntropy(deviceId: deviceId).write(entropy)
      let ghosts = (pairing?.ghosts ?? []) + LegacySyncPairing.retiring(directory: paths.sync)
      try syncPrepareFresh(store: ProtectedLocalStore(directory: paths.sync), deviceId: deviceId, ghosts: ghosts)
      let pairing = SyncPairing(
        deviceId: deviceId, deviceName: deviceName, folderBookmark: bookmark, folderName: url.lastPathComponent,
        folderIdentity: SyncPairing.identity(of: url), ghosts: ghosts)
      try pairingStore.save(pairing)
      LegacySyncPairing.clearRetiring(directory: paths.sync)
      self.pairing = pairing
      pendingEntropy = nil
      phraseAdded = false
      folderProblem = nil
      health = .connecting
      await begin(pairing: pairing, entropy: entropy, folderURL: url)
      return true
    } catch {
      folderProblem = String(localized: "Ardia couldn’t finish connecting. Try again.")
      return false
    }
  }

  @concurrent
  nonisolated static func check(entropy: Data, folder url: URL) async -> FolderCheck {
    syncCheckFolder(entropy: entropy, folder: CoordinatedSyncFolder(root: url))
  }

  private func reconnect(to url: URL, bookmark: Data, pairing: SyncPairing, entropy: Data) async -> Bool {
    guard await Self.check(entropy: entropy, folder: url) == .matches else {
      folderProblem = String(localized: "This folder doesn’t have your Mac’s sync data.")
      return false
    }
    var updated = pairing
    updated.folderBookmark = bookmark
    updated.folderName = url.lastPathComponent
    updated.folderIdentity = SyncPairing.identity(of: url)
    updated.folderSubfolder = nil
    try? pairingStore.save(updated)
    self.pairing = updated
    folderProblem = nil
    health = .connecting
    await begin(pairing: updated, entropy: entropy, folderURL: url)
    return true
  }

  private func changeFolder(to url: URL, bookmark: Data, pairing: SyncPairing, session: SyncClient) async -> Bool {
    guard let entropy = try? KeychainItem.syncEntropy(deviceId: pairing.deviceId).read() else { return false }
    guard await Self.check(entropy: entropy, folder: url) == .matches else {
      folderProblem = String(localized: "This folder doesn’t have your Mac’s sync data.")
      health = .folderProblem
      return false
    }
    let folder = CoordinatedSyncFolder(root: url)
    let identity = SyncPairing.identity(of: url)
    do {
      try await session.session.changeFolder(folder: folder, folderIdentity: identity)
    } catch {
      health = .folderProblem
      return false
    }
    var updated = pairing
    updated.folderBookmark = bookmark
    updated.folderName = url.lastPathComponent
    updated.folderIdentity = identity
    updated.folderSubfolder = nil
    try? pairingStore.save(updated)
    self.pairing = updated
    self.folder = folder
    folderProblem = nil
    await cycleNow()
    return true
  }

  public func setDeviceName(_ name: String) {
    let clean = SyncPairing.cleanDeviceName(name)
    guard !clean.isEmpty, var pairing else { return }
    pairing.deviceName = clean
    try? pairingStore.save(pairing)
    self.pairing = pairing
    Task { await cycleNow() }
  }

  public func stop() async -> Bool {
    guard let pairing else { return true }
    isStopping = true
    defer { isStopping = false }
    cancelCycle()
    foregroundTimer?.cancel()
    if let session, let client = runtime.client {
      let local = await LocalBrowsingBuilder.build(client: client, deviceName: deviceName, fetchedDue: [])
      if (try? await session.stop(local)) != true { try? await session.retire() }
    }
    KeychainItem.syncEntropy(deviceId: pairing.deviceId).delete()
    pairingStore.remove()
    session = nil
    folder = nil
    self.pairing = nil
    view = nil
    health = .off
    runtime.setSyncView(nil)
    onViewChanged?(nil)
    return true
  }

  public func send(url: String, title: String, to deviceId: String, profile: String) async -> Bool {
    guard let session else { return false }
    let key = UUID().uuidString.lowercased()
    do {
      try await session.send(url: url, title: title, to: deviceId, profile: profile, key: key)
      Task { await cycleNow() }
      return true
    } catch {
      return false
    }
  }
}

nonisolated enum LocalBrowsingBuilder {
  static let tabLimit = 30
  static let visitWindowMs: Int64 = 90 * 24 * 60 * 60 * 1000
  static let visitLimit = 5000

  @concurrent
  static func build(client: CoreClient, deviceName: String, fetchedDue: [String], now: Date = .now) async -> LocalBrowsing {
    let open = client.tabs.snapshot().open
    let tabs =
      open
      .filter { !$0.isPrivate && ($0.url.hasPrefix("https://") || $0.url.hasPrefix("http://")) }
      .sorted { $0.lastActiveMs > $1.lastActiveMs }
      .prefix(tabLimit)
      .map { LocalTabRecord(url: $0.url, title: $0.title, lastActiveMs: $0.lastActiveMs, profileSyncId: $0.spaceId) }
    let visits = await recentVisits(client: client, since: now.unixMilliseconds - visitWindowMs)
    return LocalBrowsing(deviceName: deviceName, tabs: Array(tabs), visits: visits, fetchedDue: fetchedDue)
  }

  static func recentVisits(client: CoreClient, since: Int64) async -> [LocalVisitRecord]? {
    struct Key: Hashable {
      let url: String
      let space: String?
    }
    var grouped: [Key: (title: String, at: [Int64])] = [:]
    var order: [Key] = []
    var cursor: VisitCursor?
    var seen = 0
    while seen < visitLimit {
      guard let page = try? await client.history.page(before: cursor, query: "", limit: 1000, cancel: nil) else { return nil }
      for visit in page where visit.visitedMs >= since {
        let key = Key(url: visit.url, space: visit.spaceId)
        if grouped[key] == nil {
          order.append(key)
          grouped[key] = (visit.title, [])
        }
        grouped[key]?.at.append(visit.visitedMs)
      }
      seen += page.count
      guard let last = page.last, page.count == 1000, last.visitedMs >= since else { break }
      cursor = VisitCursor(visitedMs: last.visitedMs, id: last.id)
    }
    return order.compactMap { key in
      grouped[key].map { LocalVisitRecord(url: key.url, title: $0.title, visitedAtMs: $0.at, profileSyncId: key.space) }
    }
  }
}
