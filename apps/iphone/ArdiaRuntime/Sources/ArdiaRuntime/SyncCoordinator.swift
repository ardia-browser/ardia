import ArdiaCoreKit
import ArdiaDesign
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
  public static let refreshTaskIdentifier = AppIdentity.current.identifier("sync")
  public static let foregroundInterval = Duration.seconds(60)
  static let log = Logger(subsystem: AppIdentity.current.bundleRoot, category: "sync")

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
  private(set) var isHeldByLegacyInbox = false

  @ObservationIgnored let runtime: CoreRuntime
  @ObservationIgnored let paths: CorePaths
  @ObservationIgnored let pairingStore: SyncPairingStore
  @ObservationIgnored let disk: SyncDisk
  @ObservationIgnored let defaultDeviceName: String
  @ObservationIgnored var session: SyncClient?
  @ObservationIgnored private var folder: CoordinatedSyncFolder?
  @ObservationIgnored private var pendingEntropy: Data?
  @ObservationIgnored private var cycleTask: Task<Void, Never>?
  @ObservationIgnored private var cycleAgain = false
  @ObservationIgnored private var lastCycleSucceeded = false
  @ObservationIgnored private var starting: Task<Void, Never>?
  @ObservationIgnored private var pairingEpoch = 0
  @ObservationIgnored private var foregroundTimer: Task<Void, Never>?
  @ObservationIgnored private var fetchedDue: [String] = []
  @ObservationIgnored private var recentVisits: [LocalVisitRecord]?
  @ObservationIgnored private var historyGeneration = 0
  @ObservationIgnored private var events: Task<Void, Never>?
  @ObservationIgnored private var retiring: Task<Void, Never>?
  @ObservationIgnored private var legacyInboxReplay: Task<LegacyInboxReplay, Never>?
  @ObservationIgnored private var legacyInboxFinished = false
  @ObservationIgnored public var onViewChanged: ((SyncView?) -> Void)?
  @ObservationIgnored public var onReceivedTabs: (([ReceivedTabNotice]) -> Void)?

  public init(runtime: CoreRuntime, paths: CorePaths, deviceName: String) {
    self.runtime = runtime
    self.paths = paths
    pairingStore = SyncPairingStore(directory: paths.sync)
    defaultDeviceName = SyncPairing.cleanDeviceName(deviceName)
    disk = SyncDisk(directory: paths.sync, pairingStore: pairingStore, defaultDeviceName: defaultDeviceName)
    runtime.setSyncCycle { [weak self] in await self?.cycleNow() }
    runtime.setLegacyShares(system: paths.appGroupSystem, ledger: paths.legacySharesLedger)
  }

  isolated deinit {
    clearPendingEntropy()
  }

  private func clearPendingEntropy() {
    if let count = pendingEntropy?.count, count > 0 {
      pendingEntropy?.resetBytes(in: 0..<count)
    }
    pendingEntropy = nil
  }

  private func deleteSyncEntropy(deviceId: String) {
    KeychainItem.deleteSyncEntropy(deviceId: deviceId, preservingExpo: LegacySyncPairing.expoReferences(deviceId, directory: paths.sync))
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
    await replayLegacyInbox()
    let epoch = pairingEpoch
    let loaded = await disk.loadPairing()
    guard epoch == pairingEpoch else { return }
    if let loadedHealth = loaded.health { health = loadedHealth }
    guard let pairing = loaded.pairing else {
      Task { await self.retirePending() }
      return
    }
    self.pairing = pairing
    health = .connecting
    let entropy: Data
    let read = await disk.entropy(deviceId: pairing.deviceId)
    guard epoch == pairingEpoch, self.pairing?.deviceId == pairing.deviceId else { return }
    switch read {
    case .success(let data):
      entropy = data
    case .failure(.unavailable):
      health = .offline
      return
    case .failure:
      health = .needsReset
      return
    }
    let resolved = await disk.resolveFolder(pairing)
    guard epoch == pairingEpoch, let current = self.pairing, current.deviceId == pairing.deviceId else { return }
    guard let resolved else {
      health = .folderProblem
      return
    }
    var started = current
    started.folderBookmark = resolved.pairing.folderBookmark
    started.folderIdentity = resolved.pairing.folderIdentity
    if started != current { try? pairingStore.save(started) }
    self.pairing = started
    await begin(pairing: started, entropy: entropy, folderURL: resolved.url)
  }

  private func retirePending() async {
    if let retiring { return await retiring.value }
    guard pairing == nil, await disk.pendingStop() != nil else { return }
    let task = Task { await self.retireAfterLegacyInbox() }
    retiring = task
    await task.value
    retiring = nil
  }

  private func retireAfterLegacyInbox() async {
    guard await legacyInboxAllowsSync() else { return }
    guard pairing == nil, let stopped = await disk.pendingStop() else { return }
    await retire(stopped)
  }

  @concurrent
  private nonisolated static func retiring(_ stopped: SyncPairing) async -> (entropy: Data, folder: URL)? {
    guard let entropy = try? KeychainItem.readSyncEntropy(deviceId: stopped.deviceId),
      let folderURL = SyncPairing.resolveBookmark(stopped.folderBookmark)
    else { return nil }
    return (entropy, folderURL)
  }

  private func retire(_ stopped: SyncPairing) async {
    guard let (entropy, folderURL) = await Self.retiring(stopped), let client = await runtime.openedClient() else { return }
    let store = ProtectedLocalStore(directory: paths.sync)
    try? store.remove(file: .snapshot)
    let identity = stopped.folderIdentity.isEmpty ? LegacySyncPairing.expoIdentity(scope: folderURL, subfolder: stopped.folderSubfolder) : stopped.folderIdentity
    let folder = CoordinatedSyncFolder(root: folderURL, subfolder: stopped.folderSubfolder)
    let start = SyncStart(deviceId: stopped.deviceId, entropy: entropy, folderIdentity: identity, chainSeen: stopped.chainSeen)
    guard let started = try? await client.startSync(start, folder: folder, store: store) else { return }
    let local = LocalBrowsing(deviceName: stopped.deviceName, tabs: nil, visits: nil, fetchedDue: [])
    guard (try? await started.client.stop(local)) == true else {
      try? await started.client.retire()
      return
    }
    deleteSyncEntropy(deviceId: stopped.deviceId)
    try? SyncStopping.landed(stopped.deviceId, directory: paths.sync)
  }

  private func begin(pairing: SyncPairing, entropy: Data, folderURL: URL) async {
    let epoch = pairingEpoch
    let opened = await runtime.openedClient()
    guard epoch == pairingEpoch else { return }
    guard let client = opened else {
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
      guard epoch == pairingEpoch else { return }
      self.session = started.client
      self.folder = folder
      if case .read(let snapshot) = started.cached {
        apply(view: snapshot.view, syncedAtMs: snapshot.syncedAtMs)
      }
      health = .ok(syncedAtMs: lastSyncedAtMs)
      await cycleNow()
    } catch {
      guard epoch == pairingEpoch else { return }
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
        guard !Task.isCancelled, let self else { return }
        await self.cycleNow()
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
    guard session != nil else {
      if pairing == nil, await disk.pendingStop() != nil {
        await retirePending()
      } else {
        await replayLegacyInbox()
      }
      return false
    }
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
    guard await legacyInboxAllowsSync(), !Task.isCancelled, !isStopping else { return }
    let epoch = pairingEpoch
    let due = fetchedDue
    let generation = historyGeneration
    let local = await LocalBrowsingBuilder.build(client: client, deviceName: deviceName, fetchedDue: due, knownVisits: recentVisits)
    if generation == historyGeneration { recentVisits = local.visits }
    do {
      let cycle = try await session.cycle(local, deadline: deadline)
      if epoch == pairingEpoch {
        fetchedDue = cycle.visitsDue
        pending = cycle.pending
        if cycle.chainSeen, var pairing, !pairing.chainSeen {
          pairing.chainSeen = true
          self.pairing = pairing
          try? pairingStore.save(pairing)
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
      }
      if legacySettled {
        let notices = await open(received: cycle.received, session: session, client: client)
        await remove(cycle.historyRemoved, session: session, client: client)
        if !notices.isEmpty { onReceivedTabs?(notices) }
      }
    } catch {
      guard epoch == pairingEpoch else { return }
      switch CoreMapping.error(error) {
      case .sync(.damaged): health = .needsReset
      case .sync(.folderUnreadable): health = .folderProblem
      case .cancelled: break
      default: health = .offline
      }
    }
  }

  private var legacySettled: Bool {
    runtime.legacyImportSettled || !FileManager.default.fileExists(atPath: paths.legacyExpoDatabase.path(percentEncoded: false))
  }

  private func open(received: [ReceivedTab], session: SyncClient, client: CoreClient) async -> [ReceivedTabNotice] {
    guard !received.isEmpty else { return [] }
    var ledger = await SyncDisk.loadLedger(paths.inboxLedger)
    var held = Set(client.tabs.snapshot().open.compactMap(\.receivedKey))
    var handled: [ReceivedTab] = []
    var opened: [String] = []
    var notices: [ReceivedTabNotice] = []
    for tab in received.prefix(64) {
      if ledger.contains(InboxLedger.tab(tab.key)) {
        handled.append(tab)
        continue
      }
      if held.contains(tab.key) {
        opened.append(InboxLedger.tab(tab.key))
        handled.append(tab)
        continue
      }
      let spaceId = tab.profileSyncId.isEmpty ? nil : tab.profileSyncId
      switch openReceived(key: tab.key, url: tab.url, title: tab.title, fromDevice: tab.fromDevice, fromDeviceId: tab.fromDeviceId, spaceId: spaceId) {
      case .refused:
        handled.append(tab)
      case .failed:
        break
      case .opened(let notice):
        held.insert(tab.key)
        handled.append(tab)
        opened.append(InboxLedger.tab(tab.key))
        notices.append(notice)
      }
    }
    if !opened.isEmpty {
      do {
        try await client.checkpoint()
      } catch {
        Self.log.error("sync.received.commit \(String(describing: CoreMapping.error(error)), privacy: .public)")
        return notices
      }
      ledger.remember(opened)
      guard await SyncDisk.saveLedger(ledger, to: paths.inboxLedger) else {
        Self.log.error("sync.received.ledger")
        return notices
      }
    }
    do {
      try await session.acknowledge(handled)
    } catch {
      Self.log.error("sync.received.ack \(String(describing: CoreMapping.error(error)), privacy: .public)")
    }
    return notices
  }

  private enum ReceivedOpen {
    case opened(ReceivedTabNotice)
    case refused
    case failed
  }

  private func openReceived(key: String, url: String, title: String, fromDevice: String, fromDeviceId: String, spaceId: String?) -> ReceivedOpen {
    guard let validated = try? runtime.validateExternalUrl(url, source: .sync), validated.kind == .web else { return .refused }
    let title = cleanTitle(title: title)
    let request = OpenRequest(
      url: validated.url, title: title, origin: .sent, isPrivate: false, after: nil, selecting: false,
      spaceId: spaceId, received: Received(key: key, fromDevice: fromDevice.isEmpty ? nil : fromDevice), pinnedKey: nil)
    guard let result = try? runtime.applyMobile(.open(request: request)) else { return .failed }
    guard result.opened != nil else { return .refused }
    return .opened(ReceivedTabNotice(title: title, url: validated.url, device: fromDevice, deviceID: fromDeviceId, spaceID: spaceId))
  }

  private func remove(_ removals: [HistoryRemoval], session: SyncClient, client: CoreClient) async {
    guard !removals.isEmpty else { return }
    var done: [HistoryRemoval] = []
    for removal in removals {
      if await deleteHistory(urls: removal.urls, profileSyncId: removal.profileSyncId, includesUnassigned: removal.includesUnassigned, client: client) {
        done.append(removal)
      }
    }
    guard !done.isEmpty else { return }
    do {
      try await session.acknowledgeRemovals(done)
    } catch {
      Self.log.error("sync.removals.ack \(String(describing: CoreMapping.error(error)), privacy: .public)")
    }
  }

  private func deleteHistory(urls: [String], profileSyncId: String?, includesUnassigned: Bool, client: CoreClient) async -> Bool {
    let scope: HistoryScope = profileSyncId.map { .space(id: $0) } ?? .everywhere
    do {
      _ = try await client.history.deleteUrls(urls: urls, scope: scope)
      if includesUnassigned, profileSyncId != nil {
        _ = try await client.history.deleteUrls(urls: urls, scope: .noSpace)
      }
      return true
    } catch {
      Self.log.error("sync.removals.delete \(String(describing: CoreMapping.error(folding: error)), privacy: .public)")
      return false
    }
  }

  private enum LegacyInboxReplay {
    case finished
    case removalsDone
    case removalsPending

    var removalsDone: Bool { self != .removalsPending }
  }

  func legacyInboxAllowsSync() async -> Bool {
    let allowed = await replayLegacyInbox()
    isHeldByLegacyInbox = !allowed
    guard !allowed else { return true }
    Self.log.info("sync.legacy-inbox.held")
    if case .ok = health { health = .connecting }
    return false
  }

  @discardableResult
  func replayLegacyInbox() async -> Bool {
    if legacyInboxFinished { return true }
    if let legacyInboxReplay { return await legacyInboxReplay.value.removalsDone }
    let task = Task { await self.performLegacyInboxReplay() }
    legacyInboxReplay = task
    let outcome = await task.value
    legacyInboxReplay = nil
    if outcome == .finished { legacyInboxFinished = true }
    return outcome.removalsDone
  }

  private func performLegacyInboxReplay() async -> LegacyInboxReplay {
    let inbox: LegacyPhoneInbox
    var ledger: InboxLedger
    switch await Self.readLegacyInbox(paths.legacyPhoneInbox, ledger: paths.inboxLedger) {
    case .finished:
      return .finished
    case .unreadable:
      Self.log.error("sync.legacy-inbox.unreadable")
      return .removalsPending
    case .ledgerFailed:
      Self.log.error("sync.legacy-inbox.ledger")
      return .removalsPending
    case .ready(let read, let readLedger):
      inbox = read
      ledger = readLedger
    }
    guard legacySettled, let client = runtime.client else { return .removalsPending }
    var held = Set(client.tabs.snapshot().open.compactMap(\.receivedKey))
    var handled: [String] = []
    var opened: [String] = []
    var notices: [ReceivedTabNotice] = []
    var complete = true
    for tab in inbox.received where !ledger.contains(InboxLedger.tab(tab.key)) {
      if held.contains(tab.key) {
        opened.append(InboxLedger.tab(tab.key))
        continue
      }
      let spaceId = tab.profileSyncId.isEmpty ? nil : tab.profileSyncId
      switch openReceived(key: tab.key, url: tab.url, title: tab.title, fromDevice: tab.fromDevice, fromDeviceId: tab.fromDeviceId, spaceId: spaceId) {
      case .refused:
        handled.append(InboxLedger.tab(tab.key))
      case .failed:
        complete = false
      case .opened(let notice):
        held.insert(tab.key)
        opened.append(InboxLedger.tab(tab.key))
        notices.append(notice)
      }
    }
    if !opened.isEmpty {
      do {
        try await client.checkpoint()
        handled += opened
      } catch {
        Self.log.error("sync.legacy-inbox.commit \(String(describing: CoreMapping.error(error)), privacy: .public)")
        complete = false
      }
    }
    var removalsDone = true
    var removed = 0
    for removal in inbox.removals where !ledger.contains(InboxLedger.removal(removal.identity)) {
      do {
        _ = try await client.history.applyLegacyRemoval(
          urls: removal.urls, profileSyncId: removal.profileSyncId,
          includesUnassigned: removal.includesUnassigned, receipt: removal.receipt)
        handled.append(InboxLedger.removal(removal.identity))
        removed += 1
      } catch {
        Self.log.error("sync.legacy-inbox.removal \(String(describing: CoreMapping.error(folding: error)), privacy: .public)")
        removalsDone = false
      }
    }
    ledger.remember(handled)
    if complete && removalsDone { ledger.finishedDigest = inbox.digest }
    let saved = await SyncDisk.saveLedger(ledger, to: paths.inboxLedger)
    if !saved { Self.log.error("sync.legacy-inbox.ledger") }
    Self.log.info(
      "sync.legacy-inbox.replay opened=\(notices.count, privacy: .public) removed=\(removed, privacy: .public) pending=\(!(complete && removalsDone && saved), privacy: .public)")
    if !notices.isEmpty { onReceivedTabs?(notices) }
    guard removalsDone else { return .removalsPending }
    return complete && saved ? .finished : .removalsDone
  }

  private enum LegacyInboxRead: Sendable {
    case finished
    case unreadable
    case ledgerFailed
    case ready(LegacyPhoneInbox, InboxLedger)
  }

  @concurrent
  private nonisolated static func readLegacyInbox(_ file: URL, ledger ledgerFile: URL) async -> LegacyInboxRead {
    guard DurableFile.exists(file) else { return .finished }
    guard let inbox = LegacyPhoneInbox.read(file) else { return .unreadable }
    var ledger = InboxLedger.load(ledgerFile)
    guard ledger.prepareRemovals(inbox, at: ledgerFile) else { return .ledgerFailed }
    guard ledger.finishedDigest != inbox.digest else { return .finished }
    return .ready(inbox, ledger)
  }

  private func apply(view: SyncView, syncedAtMs: Int64?) {
    self.view = view
    if let syncedAtMs { lastSyncedAtMs = syncedAtMs }
    runtime.setSyncView(view)
    onViewChanged?(view)
  }

  private func handle(_ event: MobileEvent) {
    switch event {
    case .historyChanged, .resync:
      historyGeneration &+= 1
      recentVisits = nil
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
    clearPendingEntropy()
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
    if let pairing, let entropy = try? KeychainItem.readSyncEntropy(deviceId: pairing.deviceId) {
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
    await retirePending()
    guard await legacyInboxAllowsSync() else {
      folderProblem = String(localized: "Ardia is still applying history changes from before the update. Try again in a moment.")
      return false
    }
    do {
      let deviceId = try syncNewDeviceId()
      try KeychainItem.syncEntropy(deviceId: deviceId).write(entropy)
      let stopped = SyncStopping.load(directory: paths.sync)?.deviceIds ?? []
      let replaced = (self.pairing.map { [$0.deviceId] + $0.ghosts } ?? []) + stopped
      let ghosts = SyncStopping.unique(replaced + LegacySyncPairing.retiring(directory: paths.sync), excluding: deviceId)
      try syncPrepareFresh(store: ProtectedLocalStore(directory: paths.sync), deviceId: deviceId, ghosts: ghosts)
      let pairing = SyncPairing(
        deviceId: deviceId, deviceName: deviceName, folderBookmark: bookmark, folderName: url.lastPathComponent,
        folderIdentity: SyncPairing.identity(of: url), ghosts: ghosts, expoSeen: LegacySyncPairing.expoStamp(directory: paths.sync))
      try pairingStore.save(pairing)
      for id in stopped where id != deviceId { deleteSyncEntropy(deviceId: id) }
      SyncStopping.clear(directory: paths.sync)
      LegacySyncPairing.clearRetiring(directory: paths.sync)
      pairingEpoch &+= 1
      self.pairing = pairing
      clearPendingEntropy()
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
    let epoch = pairingEpoch
    let check = await Self.check(entropy: entropy, folder: url)
    guard epoch == pairingEpoch else { return false }
    guard check == .matches else {
      folderProblem = String(localized: "This folder doesn’t have your Mac’s sync data.")
      return false
    }
    var updated = pairing
    updated.folderBookmark = bookmark
    updated.folderName = url.lastPathComponent
    updated.folderIdentity = SyncPairing.identity(of: url)
    updated.folderSubfolder = nil
    try? pairingStore.save(updated)
    pairingEpoch &+= 1
    self.pairing = updated
    folderProblem = nil
    health = .connecting
    await begin(pairing: updated, entropy: entropy, folderURL: url)
    return true
  }

  private func changeFolder(to url: URL, bookmark: Data, pairing: SyncPairing, session: SyncClient) async -> Bool {
    guard let entropy = try? KeychainItem.readSyncEntropy(deviceId: pairing.deviceId) else { return false }
    let epoch = pairingEpoch
    let check = await Self.check(entropy: entropy, folder: url)
    guard epoch == pairingEpoch else { return false }
    guard check == .matches else {
      folderProblem = String(localized: "This folder doesn’t have your Mac’s sync data.")
      health = .folderProblem
      return false
    }
    let folder = CoordinatedSyncFolder(root: url)
    let identity = SyncPairing.identity(of: url)
    do {
      try await session.session.changeFolder(folder: folder, folderIdentity: identity)
    } catch {
      guard epoch == pairingEpoch else { return false }
      health = .folderProblem
      return false
    }
    guard epoch == pairingEpoch else { return false }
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
    guard !isStopping else { return false }
    do { try SyncStopping.record(pairing, directory: paths.sync) } catch { return false }
    pairingEpoch &+= 1
    isStopping = true
    defer { isStopping = false }
    cancelCycle()
    foregroundTimer?.cancel()
    var landed = false
    if let session, let client = runtime.client {
      if await legacyInboxAllowsSync() {
        let local = await LocalBrowsingBuilder.build(client: client, deviceName: deviceName, fetchedDue: [])
        landed = (try? await session.stop(local)) == true
      }
      if !landed { try? await session.retire() }
    }
    pairingStore.remove()
    if landed {
      try? SyncStopping.landed(pairing.deviceId, directory: paths.sync)
      deleteSyncEntropy(deviceId: pairing.deviceId)
    }
    pairingEpoch &+= 1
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
  static func build(
    client: CoreClient, deviceName: String, fetchedDue: [String], knownVisits: [LocalVisitRecord]? = nil, now: Date = .now
  ) async -> LocalBrowsing {
    let open = client.tabs.snapshot().open
    let tabs =
      open
      .filter { !$0.isPrivate && ($0.url.hasPrefix("https://") || $0.url.hasPrefix("http://")) }
      .sorted { $0.lastActiveMs > $1.lastActiveMs }
      .prefix(tabLimit)
      .map { LocalTabRecord(url: $0.url, title: $0.title, lastActiveMs: $0.lastActiveMs, profileSyncId: $0.spaceId) }
    let since = now.unixMilliseconds - visitWindowMs
    let visits: [LocalVisitRecord]? =
      if let knownVisits { trimmed(knownVisits, since: since) } else { await recentVisits(client: client, since: since) }
    return LocalBrowsing(deviceName: deviceName, tabs: Array(tabs), visits: visits, fetchedDue: fetchedDue)
  }

  static func trimmed(_ visits: [LocalVisitRecord], since: Int64) -> [LocalVisitRecord] {
    visits.compactMap { visit in
      let stamps = visit.visitedAtMs.filter { $0 >= since }
      if stamps.count == visit.visitedAtMs.count { return visit }
      return stamps.isEmpty ? nil : LocalVisitRecord(url: visit.url, title: visit.title, visitedAtMs: stamps, profileSyncId: visit.profileSyncId)
    }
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
