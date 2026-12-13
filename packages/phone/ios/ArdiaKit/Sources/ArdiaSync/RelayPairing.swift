import ArdiaSyncCore
import CryptoKit
import Foundation

struct RelayPairing: Sendable {
  let client: RelaySyncClient
  let root: Data
  static let recordPrefix = Data("CDK2".utf8)
  static let pairingKeyInfo = Data("ardia-sync-pair-cdk/v2".utf8)

  private struct Slot: Decodable {
    let slotId: String
    let openerPayload: String
    let expiresAtMs: Int64
  }

  private struct Poll: Decodable {
    let status: String
    let chainTag: String?
    let confirmBundle: String?
  }

  static func join(code: String, deviceName: String, url: String, session: URLSession) async throws -> RelayPairing {
    let normalized = code.filter { !$0.isWhitespace && $0 != "-" }.uppercased()
    guard normalized.utf8.count == 6,
          normalized.allSatisfy({ "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains($0) }),
          RelaySyncClient.isAllowedURL(url)
    else { throw RelaySyncError.invalidResponse }
    let signing = Curve25519.Signing.PrivateKey()
    let exchange = Curve25519.KeyAgreement.PrivateKey()
    let payload = [
      "code": normalized,
      "device_name": deviceName,
      "ed25519_pub": RelaySyncClient.base64URL(signing.publicKey.rawRepresentation),
      "joiner_payload": RelaySyncClient.base64URL(exchange.publicKey.rawRepresentation),
    ]
    let slot: Slot = try await request(session, url: "\(url)/v1/pair/join", payload: payload)
    guard UUID(uuidString: slot.slotId) != nil else { throw RelaySyncError.invalidResponse }
    let opener = try Curve25519.KeyAgreement.PublicKey(rawRepresentation: decode(slot.openerPayload))
    let shared = try exchange.sharedSecretFromKeyAgreement(with: opener)
    guard shared.withUnsafeBytes({ $0.contains { $0 != 0 } }) else { throw RelaySyncError.invalidResponse }
    let salt = Data((normalized + slot.slotId).utf8) + opener.rawRepresentation + exchange.publicKey.rawRepresentation
    let key = shared.hkdfDerivedSymmetricKey(using: SHA256.self, salt: salt, sharedInfo: pairingKeyInfo, outputByteCount: 32)
    let expiry = Date(timeIntervalSince1970: Double(slot.expiresAtMs) / 1000)
    let deadline = ContinuousClock.now + .seconds(max(0, min(180, expiry.timeIntervalSinceNow)))
    while ContinuousClock.now < deadline {
      let poll: Poll = try await request(session, url: "\(url)/v1/pair/\(slot.slotId)/poll?consume=true")
      if poll.status == "waiting" || poll.status == "joined" {
        try await Task.sleep(for: .seconds(2))
        continue
      }
      guard poll.status == "confirmed", let chain = poll.chainTag, let bundle = poll.confirmBundle else {
        throw RelaySyncError.invalidResponse
      }
      let sealed = try AES.GCM.SealedBox(combined: decode(bundle))
      let plain = try AES.GCM.open(sealed, using: key, authenticating: Data("\(slot.slotId):\(chain)".utf8))
      guard plain.count > 32,
            let device = String(data: plain.dropFirst(32), encoding: .utf8),
            SyncFolderAccess.isChainTag(device)
      else { throw RelaySyncError.invalidResponse }
      let root = Data(plain.prefix(32))
      guard SyncKeys(entropy: root).chainTag == chain else { throw RelaySyncError.invalidResponse }
      let client = try RelaySyncClient(baseURL: url, chainTag: chain, deviceID: device, privateKeyData: signing.rawRepresentation, session: session)
      _ = try await client.hello()
      return RelayPairing(client: client, root: root)
    }
    throw RelaySyncError.unavailable
  }

  private static func decode(_ value: String) throws -> Data {
    let base64 = value.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
    let padding = String(repeating: "=", count: (4 - base64.utf8.count % 4) % 4)
    guard let data = Data(base64Encoded: base64 + padding) else { throw RelaySyncError.invalidResponse }
    return data
  }

  private static func request<Response: Decodable>(_ session: URLSession, url: String, payload: [String: String]? = nil) async throws -> Response {
    try Task.checkCancellation()
    guard let endpoint = URL(string: url) else { throw RelaySyncError.invalidURL }
    var request = URLRequest(url: endpoint, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
    if let payload {
      request.httpMethod = "POST"
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONEncoder().encode(payload)
    }
    let (data, response) = try await session.data(for: request)
    guard let http = response as? HTTPURLResponse, (200...299).contains(http.statusCode), data.count <= 16_384 else {
      throw RelaySyncError.invalidResponse
    }
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return try decoder.decode(Response.self, from: data)
  }
}
