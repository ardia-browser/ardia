import ArdiaCoreKit
import ArdiaWeb
import Foundation
import LocalAuthentication
import Observation
import Security

nonisolated struct VaultState: Codable, Hashable, Sendable {
  var enabled: Bool
  var offerToSave: Bool
}

@Observable
public final class LiveLoginVault: LoginVault {
  public private(set) var enabled = false
  public private(set) var offerToSave = true
  public private(set) var needsPasscode = false
  public private(set) var saveFailed = false

  @ObservationIgnored private let sync: SyncCoordinator
  @ObservationIgnored private let currentSpace: () -> String?
  @ObservationIgnored private var sealed: [String: (owner: String, origin: String, username: String, sealed: String)] = [:]

  public init(sync: SyncCoordinator, currentSpace: @escaping () -> String?) {
    self.sync = sync
    self.currentSpace = currentSpace
    if let data = try? KeychainItem.loginsState.read(), let state = try? JSONDecoder().decode(VaultState.self, from: data) {
      enabled = state.enabled
      offerToSave = state.offerToSave
    }
  }

  public var count: Int {
    sync.view?.logins.reduce(0) { $0 + $1.logins.count } ?? 0
  }

  public var offersToSave: Bool { enabled && offerToSave && sync.session != nil }

  private func profile() -> ViewProfile? {
    guard let view = sync.view else { return nil }
    let space = currentSpace()
    return view.profiles.first { $0.syncId == space } ?? view.profiles.first(where: \.isDefault) ?? view.profiles.first
  }

  public func logins(for origin: LoginOrigin) async -> [SavedLogin] {
    guard enabled, let view = sync.view else { return [] }
    var found: [SavedLogin] = []
    for owner in view.logins {
      for login in owner.logins where login.origin == origin.value {
        let id = UUID().uuidString.lowercased()
        sealed[id] = (owner.owner, login.origin, login.username, login.sealed)
        found.append(SavedLogin(id: id, username: login.username, profile: owner.owner))
      }
    }
    if sealed.count > 512 { sealed = sealed.filter { entry in found.contains { $0.id == entry.key } } }
    return Array(found.prefix(LoginOffer.menuRows * 4))
  }

  public func decide(origin: LoginOrigin, username: String, password: String) async -> SaveDecision {
    guard offersToSave else { return .none }
    let existing = sync.view?.logins.contains { $0.logins.contains { $0.origin == origin.value && $0.username == username } } ?? false
    return existing ? .update : .save
  }

  public func save(origin: LoginOrigin, username: String, password: String) async -> Bool {
    guard offersToSave, let session = sync.session, let profile = profile() else { return false }
    do {
      let sealed = try await session.session.sealPassword(password: password, origin: origin.value, username: username)
      try await session.session.saveLogin(owner: profile.loginsOwner, origin: origin.value, username: username, sealed: sealed, profileSyncId: profile.syncId)
      saveFailed = false
      Task { await sync.cycleNow() }
      return true
    } catch {
      saveFailed = true
      return false
    }
  }

  public func password(for login: SavedLogin, origin: LoginOrigin) async -> String? {
    guard enabled, let entry = sealed[login.id], entry.origin == origin.value, let session = sync.session else { return nil }
    guard await authenticate() else { return nil }
    return try? await session.session.openPassword(sealed: entry.sealed, origin: entry.origin, username: entry.username)
  }

  private func authenticate() async -> Bool {
    let context = LAContext()
    context.localizedFallbackTitle = ""
    do {
      guard try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: String(localized: "Fill your saved password")) else { return false }
      _ = try KeychainItem.loginsKey.read(context: context)
      return true
    } catch KeychainProblem.missing {
      return (try? KeychainItem.loginsKey.write(Self.randomKey())) != nil
    } catch {
      return false
    }
  }

  static func randomKey() -> Data {
    var bytes = [UInt8](repeating: 0, count: 32)
    _ = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
    return Data(bytes)
  }

  public func setEnabled(_ on: Bool) -> Bool {
    if on {
      do {
        try KeychainItem.loginsKey.write(Self.randomKey())
        needsPasscode = false
      } catch {
        needsPasscode = true
        return false
      }
    }
    enabled = on
    return persist()
  }

  public func setOfferToSave(_ on: Bool) -> Bool {
    offerToSave = on
    return persist()
  }

  public func removeFromPhone() -> Bool {
    sealed.removeAll()
    enabled = false
    KeychainItem.loginsKey.delete()
    return KeychainItem.loginsState.delete()
  }

  private func persist() -> Bool {
    guard let data = try? JSONEncoder().encode(VaultState(enabled: enabled, offerToSave: offerToSave)) else { return false }
    do {
      try KeychainItem.loginsState.write(data)
      return true
    } catch {
      return false
    }
  }
}
