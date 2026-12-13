import ArdiaSyncCore
import CryptoKit
import Foundation
import Synchronization
import Testing
@testable import ArdiaSync

@MainActor
@Suite struct RelayRecoveryTests {
  @Test func recoveryKitRetryAfterKeychainFailureReusesTheEnrolledRelayIdentity() async throws {
    let relay = FakeRelay()
    let kit = RelayKit()
    relay.createChain(kit.chainTag)
    let dir = try relayTestDirectory()
    defer { try? FileManager.default.removeItem(at: dir) }
    let keys = FlakyKeys()
    keys.failNextSave { !$0.hasPrefix("relay-ed25519:") }

    let first = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = first.appWillResignActive()
    first.start()
    #expect(await first.connectRelay(phrase: kit.phrase, url: relay.url) == .keychainFailed)
    #expect(relay.recoveries == 1)
    let enrolled = try #require(relay.enrolledDevices.first)
    #expect(SyncFiles(directory: dir).loadMeta().pendingRelay?.deviceId == enrolled)

    let relaunched = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = relaunched.appWillResignActive()
    relaunched.start()
    #expect(await relaunched.connectRelay(phrase: kit.phrase, url: relay.url) == .connected)
    #expect(relay.recoveries == 1)
    #expect(relay.enrolledDevices == [enrolled])
    let meta = SyncFiles(directory: dir).loadMeta()
    #expect(meta.deviceId == enrolled)
    #expect(meta.pendingRelay == nil)
    #expect(keys.load(account: enrolled) == SyncService.relayRecord(root: kit.root))
    #expect(keys.load(account: "relay-ed25519:\(enrolled)").flatMap(FakeRelay.publicKey(of:)) == relay.publicKey(of: enrolled))
    _ = await relaunched.stopSyncing()
  }

  @Test func recoveryKitRepairKeepsTheSigningSeedWhenTheKeychainFails() async throws {
    let relay = FakeRelay()
    let kit = RelayKit()
    relay.createChain(kit.chainTag)
    let dir = try relayTestDirectory()
    defer { try? FileManager.default.removeItem(at: dir) }
    let device = try await establishRelayDevice(kit, on: relay, in: dir)
    let seedAccount = "relay-ed25519:\(device.id)"
    let keys = FlakyKeys()
    keys.save(device.seed, account: seedAccount)

    let service = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = service.appWillResignActive()
    service.start()
    #expect(service.phase == .locked)
    keys.failNextSave { $0 == device.id }
    #expect(await service.connectRelay(phrase: kit.phrase, url: relay.url) == .keychainFailed)
    #expect(keys.load(account: seedAccount) == device.seed)
    #expect(keys.load(account: device.id) == nil)
    #expect(service.phase == .locked)

    #expect(await service.connectRelay(phrase: kit.phrase, url: relay.url) == .connected)
    #expect(relay.recoveries == 0)
    #expect(SyncFiles(directory: dir).loadMeta().deviceId == device.id)
    #expect(keys.load(account: device.id) == SyncService.relayRecord(root: kit.root))
    #expect(keys.load(account: seedAccount) == device.seed)
    _ = await service.stopSyncing()
  }

  @Test func unreadableRelayStateAsksForTheRecoveryKitInsteadOfRetrying() async throws {
    let relay = FakeRelay()
    let kit = RelayKit()
    relay.createChain(kit.chainTag)
    let dir = try relayTestDirectory()
    defer { try? FileManager.default.removeItem(at: dir) }
    let device = try await establishRelayDevice(kit, on: relay, in: dir)
    let keys = FlakyKeys()
    keys.save(SyncService.relayRecord(root: kit.root), account: device.id)
    keys.save(device.seed, account: "relay-ed25519:\(device.id)")
    try corruptState(in: dir)

    let service = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = service.appWillResignActive()
    service.start()
    for _ in 0..<3 where service.phase != .locked {
      await service.syncNow()
      await service.transitionsSettled()
    }
    #expect(service.phase == .locked)
    #expect(service.isEnabled)
    #expect(!service.isCycleRunning)
    var meta = SyncFiles(directory: dir).loadMeta()
    #expect(meta.relayNeedsRecovery == true)
    #expect(meta.deviceId == device.id)
    #expect(keys.load(account: device.id) != nil)
    #expect(keys.load(account: "relay-ed25519:\(device.id)") == device.seed)
    #expect(FileManager.default.fileExists(atPath: SyncFiles(directory: dir).stateURL.path))

    let requests = relay.requestCount
    let relaunched = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = relaunched.appWillResignActive()
    relaunched.start()
    await relaunched.syncNow()
    #expect(relaunched.phase == .locked)
    #expect(relay.requestCount == requests)

    #expect(await relaunched.connectRelay(phrase: kit.phrase, url: relay.url) == .connected)
    meta = SyncFiles(directory: dir).loadMeta()
    let replacement = try #require(meta.deviceId)
    #expect(replacement != device.id)
    #expect(meta.relayNeedsRecovery == nil)
    #expect(relay.recoveries == 1)
    #expect(keys.load(account: device.id) == nil)
    _ = await relaunched.stopSyncing()
  }

  @Test func stoppingWithUnreadableRelayStateKeepsKeysUntilTheRelayRemovalLands() async throws {
    let relay = FakeRelay()
    let kit = RelayKit()
    relay.createChain(kit.chainTag)
    let dir = try relayTestDirectory()
    defer { try? FileManager.default.removeItem(at: dir) }
    let device = try await establishRelayDevice(kit, on: relay, in: dir)
    let keys = FlakyKeys()
    keys.save(SyncService.relayRecord(root: kit.root), account: device.id)
    keys.save(device.seed, account: "relay-ed25519:\(device.id)")
    try corruptState(in: dir)

    let source = FakeSource()
    source.ready = false
    let service = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    service.source = source
    _ = service.appWillResignActive()
    service.start()
    await service.syncNow()
    relay.isDown = true
    _ = await service.stopSyncing()
    #expect(service.phase == .off)
    var meta = SyncFiles(directory: dir).loadMeta()
    #expect(meta.retiringDeviceId == device.id)
    #expect(meta.deviceId == nil)
    #expect(keys.load(account: device.id) != nil)
    #expect(keys.load(account: "relay-ed25519:\(device.id)") == device.seed)

    relay.isDown = false
    let published = relay.pushes(from: device.id)
    service.start()
    await service.transitionsSettled()
    meta = SyncFiles(directory: dir).loadMeta()
    #expect(meta.retiringDeviceId == nil)
    #expect(relay.pushes(from: device.id) > published)
    #expect(keys.load(account: device.id) == nil)
    #expect(keys.load(account: "relay-ed25519:\(device.id)") == nil)
  }

  @Test func pendingRelayRetirementWithUnreadableStateRetriesUntilTheRelayRemovalLands() async throws {
    let relay = FakeRelay()
    let kit = RelayKit()
    relay.createChain(kit.chainTag)
    let dir = try relayTestDirectory()
    defer { try? FileManager.default.removeItem(at: dir) }
    let device = try await establishRelayDevice(kit, on: relay, in: dir)
    var retiring = SyncMeta(deviceId: nil, folder: .relay(url: relay.url), enabled: false)
    retiring.retiringDeviceId = device.id
    retiring.chainSeen = true
    try SyncFiles(directory: dir).saveMeta(retiring)
    let keys = FlakyKeys()
    keys.save(SyncService.relayRecord(root: kit.root), account: device.id)
    keys.save(device.seed, account: "relay-ed25519:\(device.id)")
    try corruptState(in: dir)

    relay.isDown = true
    let service = SyncService(directory: dir, keyStore: keys, relaySession: relay.session)
    _ = service.appWillResignActive()
    service.start()
    await service.transitionsSettled()
    #expect(SyncFiles(directory: dir).loadMeta().retiringDeviceId == device.id)
    #expect(keys.load(account: device.id) != nil)
    #expect(keys.load(account: "relay-ed25519:\(device.id)") == device.seed)

    relay.isDown = false
    let published = relay.pushes(from: device.id)
    service.start()
    await service.transitionsSettled()
    #expect(SyncFiles(directory: dir).loadMeta().retiringDeviceId == nil)
    #expect(relay.pushes(from: device.id) > published)
    #expect(keys.load(account: device.id) == nil)
    #expect(keys.load(account: "relay-ed25519:\(device.id)") == nil)
  }
}

struct RelayKit {
  let entropy: Data
  let phrase: String
  let root: Data

  init() {
    entropy = Data((0..<32).map { _ in UInt8.random(in: 0...255) })
    phrase = RecoveryPhrase.words(for: entropy).joined(separator: " ")
    root = RelaySyncClient.deriveRelaySyncRoot(phraseEntropy: entropy)
  }

  var chainTag: String { SyncKeys(entropy: root).chainTag }
}

private func relayTestDirectory() throws -> URL {
  let dir = FileManager.default.temporaryDirectory.appendingPathComponent("ardia-ios-relay-recovery-\(UUID().uuidString)", isDirectory: true)
  try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
  return dir
}

private func corruptState(in dir: URL) throws {
  let files = SyncFiles(directory: dir)
  try? FileManager.default.removeItem(at: files.freshURL)
  try Data("not a sealed state".utf8).write(to: files.stateURL)
}

@MainActor
private func establishRelayDevice(_ kit: RelayKit, on relay: FakeRelay, in dir: URL) async throws -> (id: String, seed: Data) {
  let deviceId = SyncKeys.newFileId()
  let seed = Curve25519.Signing.PrivateKey().rawRepresentation
  relay.enroll(deviceId, seed: seed)
  let client = try RelaySyncClient(baseURL: relay.url, chainTag: kit.chainTag, deviceID: deviceId, privateKeyData: seed, session: relay.session)
  try SyncEngine.prepareFresh(directory: dir, deviceId: deviceId, ghosts: [])
  let engine = try SyncEngine(directory: dir, deviceId: deviceId, entropy: kit.root, relay: client, chainSeen: true)
  let outcome = try await engine.cycle(LocalBrowsing(deviceName: "iPhone", tabs: nil, visits: nil))
  await engine.retire()
  try #require(outcome.status == .ok)
  var meta = SyncMeta(deviceId: deviceId, folder: .relay(url: relay.url), enabled: true)
  meta.chainSeen = true
  try SyncFiles(directory: dir).saveMeta(meta)
  return (deviceId, seed)
}

final class FlakyKeys: SyncKeyStore, @unchecked Sendable {
  private let lock = NSLock()
  private var items: [String: Data] = [:]
  private var failing: ((String) -> Bool)?

  func failNextSave(where matches: @escaping (String) -> Bool) {
    lock.withLock { failing = matches }
  }

  func load(account: String) -> Data? { lock.withLock { items[account] } }

  @discardableResult
  func save(_ secret: Data, account: String) -> Bool {
    lock.withLock {
      if let failing, failing(account) {
        self.failing = nil
        return false
      }
      items[account] = secret
      return true
    }
  }

  func delete(account: String) { lock.withLock { _ = items.removeValue(forKey: account) } }
}

final class FakeRelay: @unchecked Sendable {
  private struct Op {
    var seq: Int64
    var fileId: String
    var data: Data
  }

  private static let registry = Mutex<[String: FakeRelay]>([:])

  let url: String
  let session: URLSession
  private let lock = NSLock()
  private var chains: Set<String> = []
  private var devices: [String: Data] = [:]
  private var ops: [String: [Op]] = [:]
  private var nextSeq: Int64 = 0
  private var recoveryCount = 0
  private var pushers: [String] = []
  private var requests = 0
  private var down = false

  init() {
    let host = "relay-\(UUID().uuidString.lowercased()).relaystub"
    url = "https://\(host)"
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [FakeRelayProtocol.self]
    session = URLSession(configuration: configuration)
    Self.registry.withLock { $0[host] = self }
  }

  static func serving(_ host: String?) -> FakeRelay? {
    guard let host else { return nil }
    return registry.withLock { $0[host] }
  }

  static func publicKey(of seed: Data) -> Data? {
    (try? Curve25519.Signing.PrivateKey(rawRepresentation: seed))?.publicKey.rawRepresentation
  }

  var recoveries: Int { lock.withLock { recoveryCount } }
  var enrolledDevices: [String] { lock.withLock { devices.keys.sorted() } }
  var requestCount: Int { lock.withLock { requests } }
  var isDown: Bool {
    get { lock.withLock { down } }
    set { lock.withLock { down = newValue } }
  }

  func createChain(_ tag: String) { lock.withLock { _ = chains.insert(tag) } }

  func enroll(_ deviceId: String, seed: Data) {
    lock.withLock { devices[deviceId] = Self.publicKey(of: seed) }
  }

  func publicKey(of deviceId: String) -> Data? { lock.withLock { devices[deviceId] } }

  func pushes(from deviceId: String) -> Int { lock.withLock { pushers.filter { $0 == deviceId }.count } }

  func respond(to request: URLRequest, body: Data) -> (Int, Data) {
    lock.withLock {
      requests += 1
      guard !down else { return (503, Data()) }
      guard let url = request.url else { return (400, Data()) }
      let parts = url.path.split(separator: "/").map(String.init)
      guard parts.count >= 4, parts[0] == "v1", parts[1] == "chains" else { return (404, Data()) }
      let chain = parts[2]
      guard chains.contains(chain) else { return (404, Self.json(["error": "chain_not_found"])) }
      let method = request.httpMethod ?? "GET"
      if parts[3] == "recover", method == "POST" {
        guard let payload = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any],
              let device = payload["device_id"] as? String,
              let key = (payload["ed25519_pub"] as? String).flatMap(Self.decodeBase64URL)
        else { return (400, Data()) }
        recoveryCount += 1
        devices[device] = key
        return (200, Self.json([:]))
      }
      guard let device = authorizedDevice(request, path: url.path, body: body) else {
        return (401, Self.json(["error": "unauthorized"]))
      }
      if parts[3] == "hello" {
        return (200, Self.json(["log_epoch": 1, "key_epoch": 1, "scopes": [String: Any]()]))
      }
      guard parts.count >= 6, parts[3] == "scopes" else { return (404, Data()) }
      let scope = "\(chain)/\(parts[4])"
      switch (method, parts[5]) {
      case ("POST", "ops"):
        nextSeq += 1
        let fileId = request.value(forHTTPHeaderField: "x-ardia-file-id") ?? UUID().uuidString
        ops[scope, default: []].append(Op(seq: nextSeq, fileId: fileId, data: body))
        pushers.append(device)
        return (200, Self.json(["server_seq": nextSeq]))
      case ("GET", "ops"):
        let since = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "since" }?.value.flatMap(Int64.init) ?? 0
        let listed = (ops[scope] ?? []).filter { $0.seq > since }.map { op -> [String: Any] in
          ["file_id": op.fileId, "server_seq": op.seq, "inline_b64": op.data.base64EncodedString()]
        }
        return (200, Self.json(["log_epoch": 1, "ops": listed, "head_seq": nextSeq, "has_more": false]))
      case ("DELETE", "ops"):
        let ids = Set(((try? JSONSerialization.jsonObject(with: body)) as? [String: Any])?["file_ids"] as? [String] ?? [])
        ops[scope]?.removeAll { ids.contains($0.fileId) }
        return (200, Self.json([:]))
      case ("GET", "blobs"):
        guard parts.count >= 7, let op = ops[scope]?.first(where: { $0.fileId == parts[6] }) else { return (404, Data()) }
        return (200, op.data)
      default:
        return (404, Data())
      }
    }
  }

  private func authorizedDevice(_ request: URLRequest, path: String, body: Data) -> String? {
    guard let device = request.value(forHTTPHeaderField: "x-ardia-device"),
          let raw = devices[device],
          let key = try? Curve25519.Signing.PublicKey(rawRepresentation: raw),
          let stamp = request.value(forHTTPHeaderField: "x-ardia-timestamp"),
          let signature = request.value(forHTTPHeaderField: "x-ardia-signature").flatMap(Self.decodeBase64URL)
    else { return nil }
    let canonical = "\(request.httpMethod ?? "GET")\n\(path)\n\(stamp)\n\(RelaySyncClient.sha256Hex(body))"
    return key.isValidSignature(signature, for: Data(canonical.utf8)) ? device : nil
  }

  private static func json(_ object: [String: Any]) -> Data {
    (try? JSONSerialization.data(withJSONObject: object)) ?? Data()
  }

  private static func decodeBase64URL(_ text: String) -> Data? {
    var base64 = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
    while base64.count % 4 != 0 { base64 += "=" }
    return Data(base64Encoded: base64)
  }
}

final class FakeRelayProtocol: URLProtocol {
  override class func canInit(with request: URLRequest) -> Bool { FakeRelay.serving(request.url?.host()) != nil }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

  override func startLoading() {
    guard let url = request.url, let relay = FakeRelay.serving(url.host()) else {
      client?.urlProtocol(self, didFailWithError: URLError(.cannotFindHost))
      return
    }
    let (status, body) = relay.respond(to: request, body: Self.body(of: request))
    let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "application/json"])!
    client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
    client?.urlProtocol(self, didLoad: body)
    client?.urlProtocolDidFinishLoading(self)
  }

  override func stopLoading() {}

  private static func body(of request: URLRequest) -> Data {
    if let body = request.httpBody { return body }
    guard let stream = request.httpBodyStream else { return Data() }
    stream.open()
    defer { stream.close() }
    var data = Data()
    var buffer = [UInt8](repeating: 0, count: 16_384)
    while true {
      let count = stream.read(&buffer, maxLength: buffer.count)
      guard count > 0 else { break }
      data.append(buffer, count: count)
    }
    return data
  }
}
