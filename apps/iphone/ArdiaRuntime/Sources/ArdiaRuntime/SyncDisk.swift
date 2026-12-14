import ArdiaCoreKit
import Foundation

nonisolated struct SyncDisk: Sendable {
  struct PairingLoad: Sendable {
    var pairing: SyncPairing?
    var health: SyncHealth?
  }

  struct ResolvedFolder: Sendable {
    var url: URL
    var pairing: SyncPairing
  }

  let directory: URL
  let pairingStore: SyncPairingStore
  let defaultDeviceName: String

  @concurrent
  func loadPairing() async -> PairingLoad {
    guard let pairing = pairingStore.load() else { return migrateExpo() }
    if SyncStopping.load(directory: directory)?.pending?.deviceId == pairing.deviceId {
      pairingStore.remove()
      return PairingLoad(pairing: nil, health: .off)
    }
    guard LegacySyncPairing.expoChanged(since: pairing.expoSeen, directory: directory) else { return PairingLoad(pairing: stamped(pairing)) }
    return adoptExpo(replacing: pairing)
  }

  @concurrent
  func entropy(deviceId: String) async -> Result<Data, KeychainProblem> {
    do {
      return .success(try KeychainItem.readSyncEntropy(deviceId: deviceId))
    } catch {
      return .failure(error)
    }
  }

  @concurrent
  func pendingStop() async -> SyncPairing? {
    SyncStopping.load(directory: directory)?.pending
  }

  @concurrent
  func save(_ pairing: SyncPairing) async {
    try? pairingStore.save(pairing)
  }

  @concurrent
  func resolveFolder(_ pairing: SyncPairing) async -> ResolvedFolder? {
    var stale = false
    guard let url = try? URL(resolvingBookmarkData: pairing.folderBookmark, options: [.withoutUI], relativeTo: nil, bookmarkDataIsStale: &stale) else {
      return nil
    }
    var updated = pairing
    if stale, url.startAccessingSecurityScopedResource() {
      defer { url.stopAccessingSecurityScopedResource() }
      if let fresh = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
        updated.folderBookmark = fresh
      }
    }
    if updated.folderIdentity.isEmpty {
      updated.folderIdentity = LegacySyncPairing.expoIdentity(scope: url, subfolder: pairing.folderSubfolder)
    }
    if updated != pairing { try? pairingStore.save(updated) }
    return ResolvedFolder(url: url, pairing: updated)
  }

  @concurrent
  static func loadLedger(_ file: URL) async -> InboxLedger {
    InboxLedger.load(file)
  }

  @concurrent
  static func saveLedger(_ ledger: InboxLedger, to file: URL) async -> Bool {
    ledger.save(to: file)
  }

  private func migrateLegacy() -> LegacySyncPairing.Outcome {
    LegacySyncPairing.migrate(directory: directory, defaultDeviceName: defaultDeviceName) { deviceId throws(KeychainProblem) in
      try KeychainItem.expoSyncEntropy(deviceId: deviceId).read()
    }
  }

  private func migrateExpo() -> PairingLoad {
    switch migrateLegacy() {
    case .migrated(let pairing):
      PairingLoad(pairing: pairing)
    case .later:
      PairingLoad(health: .offline)
    case .lost:
      PairingLoad(health: .pairingLost)
    case .stopping:
      PairingLoad(health: .off)
    case .nothing:
      PairingLoad(health: LegacySyncPairing.retiring(directory: directory).isEmpty ? .off : .pairingLost)
    }
  }

  private func stamped(_ pairing: SyncPairing) -> SyncPairing {
    guard pairing.expoSeen == nil else { return pairing }
    var updated = pairing
    updated.expoSeen = LegacySyncPairing.expoStamp(directory: directory)
    try? pairingStore.save(updated)
    return updated
  }

  private func adoptExpo(replacing current: SyncPairing) -> PairingLoad {
    let outcome = migrateLegacy()
    switch outcome {
    case .later:
      return PairingLoad(health: .offline)
    case .migrated(var adopted):
      if adopted.deviceId == current.deviceId {
        adopted.ghosts = SyncStopping.unique(current.ghosts + adopted.ghosts, excluding: adopted.deviceId)
        try? pairingStore.save(adopted)
      } else {
        try? SyncStopping.ghost([current.deviceId] + current.ghosts, directory: directory)
      }
      return PairingLoad(pairing: adopted)
    case .lost(let lost) where lost.contains(current.deviceId):
      pairingStore.remove()
      return PairingLoad(health: .pairingLost)
    case .stopping(let stopped) where stopped.deviceId == current.deviceId:
      try? SyncStopping.ghost(current.ghosts, directory: directory)
      pairingStore.remove()
      return PairingLoad(health: .off)
    case .lost, .stopping, .nothing:
      guard Self.keyIsGone(current.deviceId) else {
        var kept = current
        kept.expoSeen = LegacySyncPairing.expoStamp(directory: directory)
        try? pairingStore.save(kept)
        return PairingLoad(pairing: kept)
      }
      try? SyncStopping.ghost([current.deviceId] + current.ghosts, directory: directory)
      pairingStore.remove()
      if case .lost = outcome { return PairingLoad(health: .pairingLost) }
      return PairingLoad(health: .off)
    }
  }

  private static func keyIsGone(_ deviceId: String) -> Bool {
    do {
      _ = try KeychainItem.readSyncEntropy(deviceId: deviceId)
      return false
    } catch .missing {
      return true
    } catch {
      return false
    }
  }
}
