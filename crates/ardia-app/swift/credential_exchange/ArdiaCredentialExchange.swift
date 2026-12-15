@_weakLinked import AuthenticationServices
import Foundation

public typealias ArdiaCredentialExchangeCallback =
  @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>?, UnsafePointer<CChar>?) -> Void

private let maxImportItems = 2000
private let maxImportBytes = 4 * 1024 * 1024

private final class CallbackBox: @unchecked Sendable {
  let context: UnsafeMutableRawPointer?
  let callback: ArdiaCredentialExchangeCallback?

  init(_ context: UnsafeMutableRawPointer?, _ callback: ArdiaCredentialExchangeCallback?) {
    self.context = context
    self.callback = callback
  }

  func succeed(_ json: String) {
    json.withCString { callback?(context, $0, nil) }
  }

  func fail(_ message: String) {
    message.withCString { callback?(context, nil, $0) }
  }
}

private struct NormalizedExport: Encodable {
  var exporterName: String
  var exporterRelyingParty: String
  var formatVersion: String
  var truncated: Bool
  var totalItemsInExport: Int
  var unsupportedCounts: [String: Int]
  var accounts: [NormalizedAccount]
}

private struct NormalizedAccount: Encodable {
  var id: String
  var userName: String
  var email: String
  var fullName: String
  var items: [NormalizedItem]
}

private struct NormalizedItem: Encodable {
  var id: String
  var title: String
  var subtitle: String
  var favorite: Bool
  var createdAt: Int64?
  var updatedAt: Int64?
  var urls: [String]
  var tags: [String]
  var credentials: [NormalizedCredential]
}

private struct NormalizedCustomField: Encodable {
  var label: String
  var value: String
  var concealed: Bool
}

private enum NormalizedCredential: Encodable {
  case basicAuth(username: String, password: String)
  case totp(
    uri: String,
    secretBase32: String,
    period: UInt16,
    digits: UInt16,
    algorithm: String,
    issuer: String,
    username: String
  )
  case note(content: String)
  case creditCard(
    number: String,
    holderName: String,
    expiryMonth: String,
    expiryYear: String,
    verificationNumber: String,
    brand: String
  )
  case address(
    street: String,
    city: String,
    state: String,
    zip: String,
    country: String,
    phone: String,
    email: String
  )
  case passkey(
    credentialId: String,
    rpId: String,
    userName: String,
    userDisplayName: String,
    userHandle: String,
    keyBase64Url: String
  )
  case customFields(fields: [NormalizedCustomField])

  private enum CodingKeys: String, CodingKey {
    case type
    case username
    case password
    case uri
    case secretBase32
    case period
    case digits
    case algorithm
    case issuer
    case content
    case number
    case holderName
    case expiryMonth
    case expiryYear
    case verificationNumber
    case brand
    case street
    case city
    case state
    case zip
    case country
    case phone
    case email
    case credentialId
    case rpId
    case userName
    case userDisplayName
    case userHandle
    case keyBase64Url
    case fields
  }

  func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch self {
    case let .basicAuth(username, password):
      try container.encode("basic-auth", forKey: .type)
      try container.encode(username, forKey: .username)
      try container.encode(password, forKey: .password)
    case let .totp(uri, secretBase32, period, digits, algorithm, issuer, username):
      try container.encode("totp", forKey: .type)
      try container.encode(uri, forKey: .uri)
      try container.encode(secretBase32, forKey: .secretBase32)
      try container.encode(period, forKey: .period)
      try container.encode(digits, forKey: .digits)
      try container.encode(algorithm, forKey: .algorithm)
      try container.encode(issuer, forKey: .issuer)
      try container.encode(username, forKey: .username)
    case let .note(content):
      try container.encode("note", forKey: .type)
      try container.encode(content, forKey: .content)
    case let .creditCard(number, holderName, expiryMonth, expiryYear, verificationNumber, brand):
      try container.encode("credit-card", forKey: .type)
      try container.encode(number, forKey: .number)
      try container.encode(holderName, forKey: .holderName)
      try container.encode(expiryMonth, forKey: .expiryMonth)
      try container.encode(expiryYear, forKey: .expiryYear)
      try container.encode(verificationNumber, forKey: .verificationNumber)
      try container.encode(brand, forKey: .brand)
    case let .address(street, city, state, zip, country, phone, email):
      try container.encode("address", forKey: .type)
      try container.encode(street, forKey: .street)
      try container.encode(city, forKey: .city)
      try container.encode(state, forKey: .state)
      try container.encode(zip, forKey: .zip)
      try container.encode(country, forKey: .country)
      try container.encode(phone, forKey: .phone)
      try container.encode(email, forKey: .email)
    case let .passkey(credentialId, rpId, userName, userDisplayName, userHandle, keyBase64Url):
      try container.encode("passkey", forKey: .type)
      try container.encode(credentialId, forKey: .credentialId)
      try container.encode(rpId, forKey: .rpId)
      try container.encode(userName, forKey: .userName)
      try container.encode(userDisplayName, forKey: .userDisplayName)
      try container.encode(userHandle, forKey: .userHandle)
      try container.encode(keyBase64Url, forKey: .keyBase64Url)
    case let .customFields(fields):
      try container.encode("custom-fields", forKey: .type)
      try container.encode(fields, forKey: .fields)
    }
  }
}

private let base32Alphabet = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")

private func base32Encode(_ data: Data) -> String {
  guard !data.isEmpty else { return "" }
  var output = ""
  output.reserveCapacity((data.count * 8 + 4) / 5)
  var buffer: UInt32 = 0
  var bitsLeft = 0
  for byte in data {
    buffer = (buffer << 8) | UInt32(byte)
    bitsLeft += 8
    while bitsLeft >= 5 {
      bitsLeft -= 5
      let index = Int((buffer >> bitsLeft) & 0x1F)
      output.append(base32Alphabet[index])
    }
  }
  if bitsLeft > 0 {
    let index = Int((buffer << (5 - bitsLeft)) & 0x1F)
    output.append(base32Alphabet[index])
  }
  return output
}

private func base64UrlEncode(_ data: Data) -> String {
  data.base64EncodedString()
    .replacingOccurrences(of: "+", with: "-")
    .replacingOccurrences(of: "/", with: "_")
    .replacingOccurrences(of: "=", with: "")
}

private func encodeIdentifier(_ data: Data) -> String {
  guard !data.isEmpty else { return "" }
  if let text = String(data: data, encoding: .utf8),
    !text.isEmpty,
    text.unicodeScalars.allSatisfy({ $0.value >= 0x20 && $0.value < 0x7F })
  {
    return text
  }
  return base64UrlEncode(data)
}

private func percentEncodeQueryComponent(_ value: String) -> String {
  var allowed = CharacterSet.alphanumerics
  allowed.insert(charactersIn: "-._~")
  return value.addingPercentEncoding(withAllowedCharacters: allowed) ?? value
}

private func buildTotpUri(
  secretBase32: String,
  algorithm: String,
  digits: UInt16,
  period: UInt16,
  issuer: String,
  username: String
) -> String {
  let encodedIssuer = percentEncodeQueryComponent(issuer)
  let encodedUser = percentEncodeQueryComponent(username)
  let label: String
  if !issuer.isEmpty && !username.isEmpty {
    label = "\(encodedIssuer):\(encodedUser)"
  } else if !username.isEmpty {
    label = encodedUser
  } else if !issuer.isEmpty {
    label = encodedIssuer
  } else {
    label = "Account"
  }
  var query = "secret=\(secretBase32)&algorithm=\(algorithm)&digits=\(digits)&period=\(period)"
  if !issuer.isEmpty {
    query += "&issuer=\(encodedIssuer)"
  }
  return "otpauth://totp/\(label)?\(query)"
}

private func parseExpiryDate(_ raw: String?) -> (String, String) {
  guard let raw else { return ("", "") }
  let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return ("", "") }
  let sep: Character = trimmed.contains("-") ? "-" : (trimmed.contains("/") ? "/" : "\0")
  guard sep != "\0" else { return ("", "") }
  let parts = trimmed.split(separator: sep, omittingEmptySubsequences: false).map(String.init)
  guard parts.count >= 2 else { return ("", "") }
  let first = parts[0]
  let second = parts[1]
  if first.count == 4, Int(first) != nil, let monthNum = Int(second), (1...12).contains(monthNum) {
    return (String(format: "%02d", monthNum), first)
  }
  if let monthNum = Int(first), (1...12).contains(monthNum), let yearNum = Int(second) {
    let year = second.count == 2 ? String(format: "%04d", 2000 + yearNum) : second
    return (String(format: "%02d", monthNum), year)
  }
  return ("", "")
}

private func epochMillis(_ date: Date?) -> Int64? {
  guard let date else { return nil }
  let ms = date.timeIntervalSince1970 * 1000.0
  guard ms.isFinite else { return nil }
  return Int64(ms.rounded())
}

@available(macOS 26.0, *)
private func normalizeExport(_ data: ASExportedCredentialData) -> NormalizedExport {
  let version: String
  switch data.formatVersion {
  case .v1:
    version = "1.0"
  @unknown default:
    version = data.formatVersion.rawValue
  }

  var totalItemsInExport = 0
  for account in data.accounts {
    totalItemsInExport += account.items.count
  }

  var keptItems = 0
  var truncated = false
  var unsupportedCounts: [String: Int] = [:]
  var normalizedAccounts: [NormalizedAccount] = []

  for account in data.accounts {
    var normalizedItems: [NormalizedItem] = []
    for item in account.items {
      if keptItems >= maxImportItems {
        truncated = true
        break
      }
      var credentials: [NormalizedCredential] = []
      for credential in item.credentials {
        switch credential {
        case let .basicAuthentication(basic):
          credentials.append(
            .basicAuth(
              username: basic.userName?.value ?? "",
              password: basic.password?.value ?? ""
            )
          )
        case let .totp(totp):
          let algorithm: String
          switch totp.algorithm {
          case .sha1:
            algorithm = "SHA1"
          case .sha256:
            algorithm = "SHA256"
          case .sha512:
            algorithm = "SHA512"
          @unknown default:
            algorithm = "SHA1"
          }
          let period = totp.period > 0 ? totp.period : 30
          let digits = totp.digits > 0 ? totp.digits : 6
          let secretBase32 = base32Encode(totp.secret)
          let issuer = totp.issuer ?? ""
          let username = totp.userName ?? ""
          let uri = buildTotpUri(
            secretBase32: secretBase32,
            algorithm: algorithm,
            digits: digits,
            period: period,
            issuer: issuer,
            username: username
          )
          credentials.append(
            .totp(
              uri: uri,
              secretBase32: secretBase32,
              period: period,
              digits: digits,
              algorithm: algorithm,
              issuer: issuer,
              username: username
            )
          )
        case let .note(note):
          credentials.append(.note(content: note.content.value))
        case let .creditCard(card):
          let (expiryMonth, expiryYear) = parseExpiryDate(card.expiryDate?.value)
          credentials.append(
            .creditCard(
              number: card.number?.value ?? "",
              holderName: card.fullName?.value ?? "",
              expiryMonth: expiryMonth,
              expiryYear: expiryYear,
              verificationNumber: card.verificationNumber?.value ?? "",
              brand: card.cardType?.value ?? ""
            )
          )
        case let .address(address):
          credentials.append(
            .address(
              street: address.streetAddress?.value ?? "",
              city: address.city?.value ?? "",
              state: address.territory?.value ?? "",
              zip: address.postalCode?.value ?? "",
              country: address.country?.value ?? "",
              phone: address.telephone?.value ?? "",
              email: ""
            )
          )
        case let .passkey(passkey):
          credentials.append(
            .passkey(
              credentialId: base64UrlEncode(passkey.credentialID),
              rpId: passkey.relyingPartyIdentifier,
              userName: passkey.userName,
              userDisplayName: passkey.userDisplayName,
              userHandle: base64UrlEncode(passkey.userHandle),
              keyBase64Url: base64UrlEncode(passkey.key)
            )
          )
        case let .customFields(custom):
          let fields = custom.fields.map { field in
            NormalizedCustomField(
              label: field.label ?? "",
              value: field.value,
              concealed: field.fieldType == .concealedString
            )
          }
          credentials.append(.customFields(fields: fields))
        case .apiKey:
          unsupportedCounts["apiKey", default: 0] += 1
        case .driversLicense:
          unsupportedCounts["driversLicense", default: 0] += 1
        case .generatedPassword:
          unsupportedCounts["generatedPassword", default: 0] += 1
        case .identityDocument:
          unsupportedCounts["identityDocument", default: 0] += 1
        case .itemReference:
          unsupportedCounts["itemReference", default: 0] += 1
        case .passport:
          unsupportedCounts["passport", default: 0] += 1
        case .personName:
          unsupportedCounts["personName", default: 0] += 1
        case .sshKey:
          unsupportedCounts["sshKey", default: 0] += 1
        case .wifi:
          unsupportedCounts["wifi", default: 0] += 1
        @unknown default:
          unsupportedCounts["unknown", default: 0] += 1
        }
      }

      let urls = item.scope?.urls.map { $0.absoluteString } ?? []
      normalizedItems.append(
        NormalizedItem(
          id: encodeIdentifier(item.id),
          title: item.title,
          subtitle: item.subtitle ?? "",
          favorite: item.favorite,
          createdAt: epochMillis(item.created),
          updatedAt: epochMillis(item.lastModified),
          urls: urls,
          tags: item.tags,
          credentials: credentials
        )
      )
      keptItems += 1
    }

    normalizedAccounts.append(
      NormalizedAccount(
        id: encodeIdentifier(account.id),
        userName: account.userName,
        email: account.email,
        fullName: account.fullName ?? "",
        items: normalizedItems
      )
    )
  }

  return NormalizedExport(
    exporterName: data.exporterDisplayName,
    exporterRelyingParty: data.exporterRelyingPartyIdentifier,
    formatVersion: version,
    truncated: truncated,
    totalItemsInExport: totalItemsInExport,
    unsupportedCounts: unsupportedCounts,
    accounts: normalizedAccounts
  )
}

private func trimToItemCount(_ export: NormalizedExport, limit: Int) -> NormalizedExport {
  var remaining = limit
  var trimmedAccounts: [NormalizedAccount] = []
  for var account in export.accounts {
    if remaining <= 0 {
      account.items = []
    } else if account.items.count > remaining {
      account.items = Array(account.items.prefix(remaining))
      remaining = 0
    } else {
      remaining -= account.items.count
    }
    trimmedAccounts.append(account)
  }
  var copy = export
  copy.accounts = trimmedAccounts
  copy.truncated = true
  return copy
}

private func encodeWithinByteBudget(_ export: NormalizedExport) throws -> String {
  let encoder = JSONEncoder()
  var encoded = try encoder.encode(export)
  if encoded.count > maxImportBytes {
    let totalKept = export.accounts.reduce(0) { $0 + $1.items.count }
    var low = 0
    var high = totalKept
    var bestData: Data?
    while low <= high {
      let mid = (low + high) / 2
      let attempt = trimToItemCount(export, limit: mid)
      let attemptData = try encoder.encode(attempt)
      if attemptData.count <= maxImportBytes {
        bestData = attemptData
        low = mid + 1
      } else {
        high = mid - 1
      }
    }
    guard let fitted = bestData else {
      throw NSError(
        domain: "ArdiaCredentialExchange",
        code: 1,
        userInfo: [NSLocalizedDescriptionKey: "Credential export exceeds maximum payload size"]
      )
    }
    encoded = fitted
  }
  guard let text = String(data: encoded, encoding: .utf8) else {
    throw NSError(
      domain: "ArdiaCredentialExchange",
      code: 2,
      userInfo: [NSLocalizedDescriptionKey: "Failed to encode credential export as UTF-8"]
    )
  }
  return text
}

@_cdecl("ardia_credential_exchange_supported")
public func ardiaCredentialExchangeSupported() -> Bool {
  if #available(macOS 26.0, *) {
    return true
  }
  return false
}

@_cdecl("ardia_credential_exchange_import")
public func ardiaCredentialExchangeImport(
  _ tokenPtr: UnsafePointer<CChar>?,
  _ ctx: UnsafeMutableRawPointer?,
  _ cb: ArdiaCredentialExchangeCallback?
) {
  let box = CallbackBox(ctx, cb)
  guard #available(macOS 26.0, *) else {
    box.fail("Credential exchange requires macOS 26 or later")
    return
  }
  guard let tokenPtr, let uuid = UUID(uuidString: String(cString: tokenPtr)) else {
    box.fail("Invalid credential import token")
    return
  }
  Task.detached {
    do {
      let manager = ASCredentialImportManager()
      let exported = try await manager.importCredentials(token: uuid)
      let normalized = normalizeExport(exported)
      let json = try encodeWithinByteBudget(normalized)
      box.succeed(json)
    } catch {
      let message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
      box.fail(message)
    }
  }
}
