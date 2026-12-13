import ArdiaShared
@preconcurrency import ArdiaSyncCore
import Foundation

final class SyncHost {
  let files: SyncFiles
  let keys: SyncKeys
  let coordination: SyncCoordination
  private(set) var vault: SyncVault?
  private(set) var grant: SyncFolderGrant?
  private(set) var relay: RelaySyncClient?
  var journal = SyncJournal()
  var timedOut = false
  var recoveryCancelled = false
  var chainSeen = false
  let device: String

  init(device: String, files: SyncFiles, keys: SyncKeys, grant: SyncFolderGrant, coordination: SyncCoordination) {
    self.device = device
    self.files = files
    self.keys = keys
    self.coordination = coordination
    self.grant = grant
    self.relay = nil
    self.vault = Self.vault(grant.folder, keys: keys, coordination: coordination)
  }

  init(device: String, files: SyncFiles, keys: SyncKeys, relay: RelaySyncClient, coordination: SyncCoordination) {
    self.device = device
    self.files = files
    self.keys = keys
    self.coordination = coordination
    self.grant = nil
    self.relay = relay
    self.vault = nil
  }

  func use(_ grant: SyncFolderGrant) {
    self.grant = grant
    self.relay = nil
    chainSeen = false
    vault = Self.vault(grant.folder, keys: keys, coordination: coordination)
  }

  func useRelay(_ relay: RelaySyncClient) {
    self.grant = nil
    self.vault = nil
    self.relay = relay
    chainSeen = false
  }

  private static func vault(_ folder: URL, keys: SyncKeys, coordination: SyncCoordination) -> SyncVault {
    let vault = SyncVault(folder: folder, keys: keys)
    vault.coordination = coordination
    return vault
  }

  struct HostError: Error, CustomStringConvertible {
    let description: String
  }

  private struct Listing: Encodable {
    struct File: Encodable {
      var id: String
      var payload: String
    }

    struct Damaged: Encodable {
      var id: String
      var age: Double
    }

    var files: [File]
    var pending: [String]
    var damaged: [Damaged]
    var present: [String]
  }

  private final class ResultBox<T: Sendable>: @unchecked Sendable {
    var result: Result<T, Error>?
  }

  final class RelayDeadline: @unchecked Sendable {
    private let lock = NSLock()
    private var deadline: DispatchTime

    init(now: DispatchTime = .now()) {
      deadline = now + 20
    }

    func advance(now: DispatchTime = .now()) {
      lock.withLock { deadline = now + 20 }
    }

    var limit: DispatchTime { lock.withLock { deadline } }
  }

  private func runRelay<T: Sendable>(deadline: RelayDeadline = RelayDeadline(), _ work: @escaping @Sendable () async throws -> T) throws -> T {
    let semaphore = DispatchSemaphore(value: 0)
    let box = ResultBox<T>()
    let task = Task.detached {
      do {
        box.result = .success(try await work())
      } catch {
        box.result = .failure(error)
      }
      semaphore.signal()
    }
    while semaphore.wait(timeout: deadline.limit) == .timedOut {
      if coordination.isCancelled {
        task.cancel()
        throw CancellationError()
      }
      if DispatchTime.now() < deadline.limit { continue }
      task.cancel()
      timedOut = true
      throw SyncCoordination.TimedOut()
    }
    switch box.result {
    case .success(let value): return value
    case .failure(let error): throw error
    case .none: throw HostError(description: "relay call returned no result")
    }
  }

  func register(on script: ScriptEngine, now: @escaping () -> Date) {
    script.register("chainStatus") { [unowned self] _ in chainStatus() }
    script.register("read") { [unowned self] arguments in
      let recovering = arguments.dropFirst(2).first == "recovery"
      do {
        let listing: String
        do {
          listing = try read(scope: argument(arguments, 0), known: decode([String].self, argument(arguments, 1)))
        } catch is SyncCoordination.TimedOut where recovering {
          listing = #"{"error":"TimeoutError"}"#
        }
        if recovering {
          try Task.checkCancellation()
          if coordination.isCancelled { throw CancellationError() }
        }
        return listing
      } catch is CancellationError where recovering {
        recoveryCancelled = true
        return #"{"error":"AbortError"}"#
      } catch let error as SyncCoordination.TimedOut {
        timedOut = true
        throw error
      }
    }
    script.register("write") { [unowned self] arguments in
      let notAfterMs = arguments.dropFirst(2).first.flatMap(Double.init)
      return try write(scope: argument(arguments, 0), payload: argument(arguments, 1), notAfterMs: notAfterMs, now: now)
    }
    script.register("remove") { [unowned self] arguments in
      try remove(scope: argument(arguments, 0), ids: decode([String].self, argument(arguments, 1)))
      return ""
    }
    script.register("persistJournal") { [unowned self] arguments in
      try persistJournal(scope: argument(arguments, 0), batches: decode([String].self, argument(arguments, 1)))
    }
    script.register("saveState") { [unowned self] arguments in
      try saveState(argument(arguments, 0), seqs: decode([String: Int].self, argument(arguments, 1)))
    }
  }

  func chainStatus() -> String {
    if let relay {
      do {
        _ = try runRelay { _ = try await relay.hello(); return true }
        chainSeen = true
        return "ok"
      } catch RelaySyncError.chainMissing {
        return "missing"
      } catch RelaySyncError.unauthorized {
        return chainSeen ? "missing" : "unavailable"
      } catch {
        return "unavailable"
      }
    }
    guard let vault else { return "unavailable" }
    guard let names = SyncFolderAccess.coordinatedListing(vault.folder, coordination: coordination) else {
      timedOut = true
      return "unavailable"
    }
    if names.contains(vault.chainURL.lastPathComponent) {
      chainSeen = true
      return "ok"
    }
    return chainSeen || names.contains(where: { $0 != ".DS_Store" }) ? "missing" : "unavailable"
  }

  private func read(scope: String, known: [String]) throws -> String {
    if let relay {
      let scopeTag = try keys.scopeTag(scope)
      let skip = Set(known)
      let deadline = RelayDeadline()
      let coordination = self.coordination
      let pulled = try runRelay(deadline: deadline) {
        try await relay.pull(scopeTag: scopeTag, skipIDs: skip) {
          if coordination.isCancelled { throw CancellationError() }
          deadline.advance()
        }
      }
      var files: [Listing.File] = []
      var damaged: [Listing.Damaged] = []
      for item in pulled.items {
        if let plain = try? keys.open(item.data, scopeTag: scopeTag, fileId: item.fileID) {
          files.append(.init(id: item.fileID, payload: String(decoding: plain, as: UTF8.self)))
        } else {
          damaged.append(.init(id: item.fileID, age: 0))
        }
      }
      let encoded = Listing(files: files, pending: [], damaged: damaged, present: pulled.present)
      return String(decoding: try JSONEncoder().encode(encoded), as: UTF8.self)
    }
    guard let vault else { throw HostError(description: "sync storage unavailable") }
    let folder = vault.chainURL.appendingPathComponent(try keys.scopeTag(scope), isDirectory: true)
    if SyncFolderAccess.isDirectory(folder), SyncFolderAccess.coordinatedListing(folder, coordination: coordination) == nil {
      throw SyncCoordination.TimedOut()
    }
    let listing = try vault.read(scope: scope, skipping: Set(known))
    if listing.timedOut { throw SyncCoordination.TimedOut() }
    return try Self.listingJSON(listing)
  }

  private func write(scope: String, payload: String, notAfterMs: Double?, now: () -> Date) throws -> String {
    if let relay {
      let scopeTag = try keys.scopeTag(scope)
      let fileId = SyncKeys.newFileId()
      let sealed = try keys.seal(Data(payload.utf8), scopeTag: scopeTag, fileId: fileId)
      if let notAfterMs, now().timeIntervalSince1970 * 1000 >= notAfterMs { return "" }
      _ = try runRelay { try await relay.push(scopeTag: scopeTag, fileID: fileId, sealed: sealed) }
      return fileId
    }
    guard let vault else { throw HostError(description: "sync storage unavailable") }
    return try timing { try vault.write(scope: scope, payload: Data(payload.utf8), notAfterMs: notAfterMs, now: now) ?? "" }
  }

  private func remove(scope: String, ids: [String]) throws {
    if let relay {
      let scopeTag = try keys.scopeTag(scope)
      try runRelay { try await relay.removeFiles(scopeTag: scopeTag, fileIDs: ids) }
      return
    }
    guard let vault else { throw HostError(description: "sync storage unavailable") }
    try vault.remove(scope: scope, ids: ids)
  }

  private func timing<T>(_ body: () throws -> T) throws -> T {
    do {
      return try body()
    } catch let error as SyncCoordination.TimedOut {
      timedOut = true
      throw error
    }
  }

  static func listingJSON(_ listing: SyncVault.Listing) throws -> String {
    let encoded = Listing(
      files: listing.files.map { .init(id: $0.id, payload: String(decoding: $0.payload, as: UTF8.self)) },
      pending: listing.pending,
      damaged: listing.damaged.map { .init(id: $0.id, age: $0.age * 1000) },
      present: listing.present
    )
    return String(decoding: try JSONEncoder().encode(encoded), as: UTF8.self)
  }

  private func persistJournal(scope: String, batches: [String]) throws -> String {
    var next = journal
    try next.add(scope: scope, batches: batches)
    try files.writeSealed(JSONEncoder().encode(next), to: files.journalURL, keys: keys, fileId: SyncFiles.journalFile)
    journal = next
    return "ok"
  }

  private func saveState(_ state: String, seqs: [String: Int]) throws -> String {
    do {
      try files.writeSealed(Data(state.utf8), to: files.stateURL, keys: keys, fileId: SyncFiles.stateFile)
    } catch {
      return "failed"
    }
    files.clearFresh(for: device)
    var next = journal
    next.prune(saved: seqs)
    if next != journal {
      if next.entries.isEmpty {
        files.removeJournal()
      } else {
        try? files.writeSealed(JSONEncoder().encode(next), to: files.journalURL, keys: keys, fileId: SyncFiles.journalFile)
      }
      journal = next
    }
    return "ok"
  }

  private func argument(_ arguments: [String], _ index: Int) throws -> String {
    guard arguments.indices.contains(index) else { throw HostError(description: "missing argument \(index)") }
    return arguments[index]
  }

  private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try JSONDecoder().decode(type, from: Data(json.utf8))
  }
}
