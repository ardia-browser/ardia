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
    let seed = RelaySyncClient.deriveRecoverySeed(entropy: entropy)
    #expect(seed.count == 32)
    #expect(seed == RelaySyncClient.deriveRecoverySeed(entropy: entropy))
    #expect(seed != RelaySyncClient.deriveRecoverySeed(entropy: Data(repeating: 0x2b, count: 32)))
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
    let keys = SyncKeys(entropy: entropy)
    let recoverySeed = RelaySyncClient.deriveRecoverySeed(entropy: entropy)
    let bootstrapper = try RelaySyncClient(baseURL: relayURL, chainTag: keys.chainTag, deviceID: "mac-owner-\(UUID().uuidString)")
    try await bootstrapper.bootstrap(recoverySeed: recoverySeed)

    let phrase = RecoveryPhrase.words(for: entropy).joined(separator: " ")
    let service = SyncService(directory: dir, keyStore: MemoryKeyStore())
    service.start()
    #expect(!service.isEnabled)
    let result = await service.connectRelay(phrase: phrase, url: relayURL)
    #expect(result == .connected)
    #expect(service.isEnabled)
    #expect(service.folderName == "Ardia Sync")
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
}
