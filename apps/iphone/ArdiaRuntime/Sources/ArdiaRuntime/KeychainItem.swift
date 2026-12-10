import Foundation
import LocalAuthentication
import Security

nonisolated public enum KeychainProblem: Error, Hashable, Sendable {
  case missing
  case denied
  case unavailable
  case failed(OSStatus)
}

nonisolated public struct KeychainItem: Hashable, Sendable {
  public enum Access: Hashable, Sendable {
    case afterFirstUnlock
    case passcodeSet
    case passcodeSetWithPresence
  }

  public static let syncService = "Ardia Sync Key"
  public static let loginsService = "com.ardia.browser.ios.in-app-logins"

  public let service: String
  public let account: String
  public let access: Access

  public init(service: String, account: String, access: Access) {
    self.service = service
    self.account = account
    self.access = access
  }

  public static func syncEntropy(deviceId: String) -> KeychainItem {
    KeychainItem(service: syncService, account: deviceId, access: .afterFirstUnlock)
  }

  public static let loginsState = KeychainItem(service: loginsService, account: "state", access: .passcodeSet)
  public static let loginsKey = KeychainItem(service: loginsService, account: "key", access: .passcodeSetWithPresence)

  private var query: [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecUseDataProtectionKeychain as String: true,
      kSecAttrSynchronizable as String: false,
    ]
  }

  public func read(context: LAContext? = nil) throws(KeychainProblem) -> Data {
    var query = query
    query[kSecReturnData as String] = true
    query[kSecMatchLimit as String] = kSecMatchLimitOne
    if let context { query[kSecUseAuthenticationContext as String] = context }
    var result: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &result)
    switch status {
    case errSecSuccess:
      guard let data = result as? Data else { throw .failed(status) }
      return data
    case errSecItemNotFound: throw .missing
    case errSecUserCanceled, errSecAuthFailed: throw .denied
    case errSecInteractionNotAllowed: throw .unavailable
    default: throw .failed(status)
    }
  }

  public func write(_ data: Data) throws(KeychainProblem) {
    delete()
    var attributes = query
    attributes[kSecValueData as String] = data
    attributes[kSecAttrLabel as String] = service
    switch access {
    case .afterFirstUnlock:
      attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    case .passcodeSet:
      attributes[kSecAttrAccessible as String] = kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly
    case .passcodeSetWithPresence:
      guard
        let control = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .userPresence, nil)
      else { throw .unavailable }
      attributes[kSecAttrAccessControl as String] = control
    }
    let status = SecItemAdd(attributes as CFDictionary, nil)
    switch status {
    case errSecSuccess: return
    case errSecInteractionNotAllowed, errSecNotAvailable: throw .unavailable
    default: throw .failed(status)
    }
  }

  @discardableResult
  public func delete() -> Bool {
    let status = SecItemDelete(query as CFDictionary)
    return status == errSecSuccess || status == errSecItemNotFound
  }
}
