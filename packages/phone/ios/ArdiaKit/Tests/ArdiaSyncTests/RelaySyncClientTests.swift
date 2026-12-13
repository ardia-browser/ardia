import ArdiaSyncCore
import Foundation
import Testing
@testable import ArdiaSync

struct RelaySyncClientTests {
  @Test func rejectsPlainHttpOutsideLoopback() {
    #expect(RelaySyncClient.isAllowedURL("https://sync.ardia.dev"))
    #expect(RelaySyncClient.isAllowedURL("http://127.0.0.1:4321"))
    #expect(RelaySyncClient.isAllowedURL("http://localhost:4321"))
    #expect(!RelaySyncClient.isAllowedURL("http://sync.ardia.dev"))
    #expect(!RelaySyncClient.isAllowedURL("http://192.168.1.5:4321"))
    #expect(!RelaySyncClient.isAllowedURL("http://127.0.0.1:@example.com"))
    #expect(!RelaySyncClient.isAllowedURL("http://localhost:80@relay.example"))
    #expect(!RelaySyncClient.isAllowedURL("http://localhost.example:4321"))
    #expect(!RelaySyncClient.isAllowedURL("https://?x"))
    #expect(!RelaySyncClient.isAllowedURL("https://user@sync.ardia.dev"))
  }

  @Test func sha256AndBase64UrlMatchWireFormat() {
    #expect(RelaySyncClient.sha256Hex(Data()) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    #expect(RelaySyncClient.base64URL(Data([0xfb, 0xff, 0xfe])) == "-__-")
  }

  @Test func relayFolderLocationRoundTripsAndKeepsLegacyCompatibility() throws {
    let relay = SyncFolderLocation.relay()
    #expect(relay.isRelay)
    #expect(relay.relayURL == RelaySyncClient.defaultURL)
    #expect(relay.name == "Ardia Sync")
    let encoded = try JSONEncoder().encode(relay)
    let decoded = try JSONDecoder().decode(SyncFolderLocation.self, from: encoded)
    #expect(decoded == relay)

    let legacyJSON = Data("{\"bookmark\":\"\",\"name\":\"Ardia Sync\"}".utf8)
    let legacy = try JSONDecoder().decode(SyncFolderLocation.self, from: legacyJSON)
    #expect(!legacy.isRelay)
    #expect(legacy.relayURL == nil)
  }

  @Test func deriveRecoverySeedIsDeterministic32Bytes() {
    let entropy = Data(repeating: 0x2a, count: 32)
    let seed = RelaySyncClient.deriveRecoverySeed(phraseEntropy: entropy)
    #expect(seed.count == 32)
    #expect(seed == RelaySyncClient.deriveRecoverySeed(phraseEntropy: entropy))
    #expect(seed != RelaySyncClient.deriveRecoverySeed(phraseEntropy: Data(repeating: 0x2b, count: 32)))
  }

  @Test func relaySyncRootAndRecoverySeedMatchKnownVectors() {
    let counting = Data((1...32).map { UInt8($0) })
    #expect(hex(RelaySyncClient.deriveRelaySyncRoot(phraseEntropy: counting)) == "42e26bce6aa0c6bc03ce04ad79b4f356f4a70bc07ed38130c16ac09b20e43f6e")
    #expect(hex(RelaySyncClient.deriveRecoverySeed(phraseEntropy: counting)) == "e539bc655d24bcf7fbf50b8d8d29f19c5ad89b93d897223c0c64bad5a29ed5ef")
    let repeated = Data(repeating: 0x2a, count: 32)
    #expect(hex(RelaySyncClient.deriveRelaySyncRoot(phraseEntropy: repeated)) == "569be498c8f4b6da554b01a6d0704cc5f32ebf785deb35b989a6238f905ae064")
    #expect(hex(RelaySyncClient.deriveRecoverySeed(phraseEntropy: repeated)) == "acc763bc3e900bcfcf0c11542384dd4e6498e4c68d4dc55e60c51ca7d260bafc")
  }

  @Test func relayRootSeparatesTheChainFromThePhraseAndTheRecoveryKey() {
    let entropy = Data((1...32).map { UInt8($0) })
    let root = RelaySyncClient.deriveRelaySyncRoot(phraseEntropy: entropy)
    #expect(root != entropy)
    #expect(root != RelaySyncClient.deriveRecoverySeed(phraseEntropy: entropy))
    #expect(SyncKeys(entropy: root).chainTag != SyncKeys(entropy: entropy).chainTag)
    #expect(RelaySyncClient.deriveRecoverySeed(phraseEntropy: root) != RelaySyncClient.deriveRecoverySeed(phraseEntropy: entropy))
  }

  @Test func pairingUsesTheSecondRecordAndKeyVersions() {
    #expect(RelayPairing.recordPrefix == Data("CDK2".utf8))
    #expect(RelayPairing.pairingKeyInfo == Data("ardia-sync-pair-cdk/v2".utf8))
  }

  @Test func storedKeysAreReadOnlyInTheirOwnMode() {
    let root = Data(repeating: 0x5c, count: 32)
    let record = SyncService.relayRecord(root: root)
    #expect(record == Data("CDK2".utf8) + root)
    #expect(SyncService.storedSyncKey(record, relay: true) == root)
    #expect(SyncService.storedSyncKey(root, relay: true) == nil)
    #expect(SyncService.storedSyncKey(Data("CDK1".utf8) + root, relay: true) == nil)
    #expect(SyncService.storedSyncKey(record.dropLast(), relay: true) == nil)
    #expect(SyncService.storedSyncKey(record + Data([0]), relay: true) == nil)
    #expect(SyncService.storedSyncKey(root, relay: false) == root)
    #expect(SyncService.storedSyncKey(record, relay: false) == nil)
    #expect(SyncService.storedSyncKey(Data("CDK1".utf8) + root, relay: false) == nil)
  }

  @Test @MainActor func relayStartupRefusesLegacyAndCrossModeKeys() async throws {
    let root = Data(repeating: 0x5c, count: 32)
    let seed = Data(repeating: 0x11, count: 32)
    let passwordKey = try #require(PasswordKey.derive(entropy: root))
    let folder = SyncFolderLocation(bookmark: Data(), subfolder: nil, name: "Folder")
    let cases: [(SyncFolderLocation, Data, Data?, SyncPhase, Data?)] = [
      (.relay(), root, seed, .reset, nil),
      (.relay(), Data("CDK1".utf8) + root, seed, .reset, nil),
      (.relay(), SyncService.relayRecord(root: root), nil, .locked, passwordKey),
      (folder, SyncService.relayRecord(root: root), nil, .locked, nil),
      (folder, root, nil, .needsFolderAccess, passwordKey),
    ]
    for (location, secret, signingSeed, expected, expectedPasswordKey) in cases {
      let dir = FileManager.default.temporaryDirectory.appendingPathComponent("ardia-ios-relay-keys-\(UUID().uuidString)", isDirectory: true)
      defer { try? FileManager.default.removeItem(at: dir) }
      try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      let deviceId = SyncKeys.newFileId()
      try SyncFiles(directory: dir).saveMeta(SyncMeta(deviceId: deviceId, folder: location, enabled: true))
      let store = MemoryKeyStore()
      store.save(secret, account: deviceId)
      if let signingSeed { store.save(signingSeed, account: "relay-ed25519:\(deviceId)") }
      let service = SyncService(directory: dir, keyStore: store)
      service.start()
      #expect(service.isEnabled == (expected != .reset))
      #expect(service.phase == expected)
      #expect(service.loginsPasswordKey() == expectedPasswordKey)
      if expected == .reset {
        #expect(service.statusText.contains("pair this iPhone again"))
        await service.acknowledgeReset()
        #expect(store.accounts.isEmpty)
        #expect(service.phase == .off)
      }
    }
  }

  @Test @MainActor func mobileSyncIsOffByDefault() async {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("ardia-ios-sync-off-\(UUID().uuidString)", isDirectory: true)
    defer { try? FileManager.default.removeItem(at: dir) }
    let service = SyncService(directory: dir, keyStore: MemoryKeyStore())
    service.start()
    #expect(!service.isEnabled)
    #expect(service.phase == .off)
  }

  @Test @MainActor func connectRelayBootstrapsAndSyncsAgainstLiveRelay() async throws {
    guard let relayURL = ProcessInfo.processInfo.environment["ARDIA_TEST_RELAY_URL"], !relayURL.isEmpty else {
      return
    }
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("ardia-ios-relay-e2e-\(UUID().uuidString)", isDirectory: true)
    defer { try? FileManager.default.removeItem(at: dir) }
    let entropy = Data((1...32).map { UInt8($0) })
    let root = RelaySyncClient.deriveRelaySyncRoot(phraseEntropy: entropy)
    let keys = SyncKeys(entropy: root)
    let recoverySeed = RelaySyncClient.deriveRecoverySeed(phraseEntropy: entropy)
    let bootstrapper = try RelaySyncClient(baseURL: relayURL, chainTag: keys.chainTag, deviceID: "mac-owner-\(UUID().uuidString)")
    try await bootstrapper.bootstrap(recoverySeed: recoverySeed)

    let phrase = RecoveryPhrase.words(for: entropy).joined(separator: " ")
    let store = MemoryKeyStore()
    let service = SyncService(directory: dir, keyStore: store)
    service.start()
    #expect(!service.isEnabled)
    let result = await service.connectRelay(phrase: phrase, url: relayURL)
    #expect(result == .connected)
    #expect(service.isEnabled)
    #expect(service.folderName == "Ardia Sync")
    let deviceId = try #require(SyncFiles(directory: dir).loadMeta().deviceId)
    #expect(store.load(account: deviceId) == SyncService.relayRecord(root: root))
    #expect(store.load(account: "relay-ed25519:\(deviceId)")?.count == 32)
    #expect(store.accounts == [deviceId, "relay-ed25519:\(deviceId)"].sorted())
    #expect(!store.values.contains(entropy))
    #expect(!store.values.contains(recoverySeed))
    await service.syncNow()
    #expect(service.phase == .updated)
    _ = await service.stopSyncing()
    #expect(!service.isEnabled)
    #expect(service.phase == .off)
  }
}

private final class MemoryKeyStore: SyncKeyStore, @unchecked Sendable {
  private let lock = NSLock()
  private var items: [String: Data] = [:]

  func load(account: String) -> Data? { lock.withLock { items[account] } }

  @discardableResult
  func save(_ secret: Data, account: String) -> Bool {
    lock.withLock { items[account] = secret }
    return true
  }

  func delete(account: String) { lock.withLock { _ = items.removeValue(forKey: account) } }

  var accounts: [String] { lock.withLock { items.keys.sorted() } }

  var values: [Data] { lock.withLock { Array(items.values) } }
}

private func hex(_ data: Data) -> String {
  data.map { String(format: "%02x", $0) }.joined()
}
