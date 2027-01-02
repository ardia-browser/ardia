import Foundation
import Observation

nonisolated public enum SiteNightShade: String, Codable, Hashable, Sendable, CaseIterable {
  case disabled
  case automatic
  case always
}

nonisolated public struct SiteEntry: Codable, Hashable, Sendable {
  public var pageZoom: Double?
  public var desktopSite: Bool?
  public var nightShade: SiteNightShade?
  public var appLinks: String?

  public init(pageZoom: Double? = nil, desktopSite: Bool? = nil, nightShade: SiteNightShade? = nil, appLinks: String? = nil) {
    self.pageZoom = pageZoom
    self.desktopSite = desktopSite
    self.nightShade = nightShade
    self.appLinks = appLinks
  }

  public var isEmpty: Bool { pageZoom == nil && desktopSite == nil && nightShade == nil && appLinks == nil }

  public init(from decoder: any Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    pageZoom = try? container.decodeIfPresent(Double.self, forKey: .pageZoom)
    desktopSite = try? container.decodeIfPresent(Bool.self, forKey: .desktopSite)
    nightShade = try? container.decodeIfPresent(SiteNightShade.self, forKey: .nightShade)
    appLinks = try? container.decodeIfPresent(String.self, forKey: .appLinks)
  }
}

nonisolated public struct SiteGrant: Codable, Hashable, Sendable, Identifiable {
  public var origin: String
  public var host: String
  public var permissions: Set<SitePermissionKind>
  public var grantedAt: Date
  var otherPermissions: [String] = []

  private enum CodingKeys: String, CodingKey {
    case origin, host, permissions, grantedAt
  }

  public var id: String { origin }

  public init(origin: String, host: String, permissions: Set<SitePermissionKind>, grantedAt: Date) {
    self.origin = origin
    self.host = host
    self.permissions = permissions
    self.grantedAt = grantedAt
  }

  public init(from decoder: any Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    origin = try container.decode(String.self, forKey: .origin)
    host = try container.decode(String.self, forKey: .host)
    let raw = try container.decode([String].self, forKey: .permissions)
    permissions = Set(raw.compactMap(SitePermissionKind.init(rawValue:)))
    otherPermissions = raw.filter { SitePermissionKind(rawValue: $0) == nil }
    grantedAt = (try? container.decode(Date.self, forKey: .grantedAt)) ?? .distantPast
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    try container.encode(origin, forKey: .origin)
    try container.encode(host, forKey: .host)
    try container.encode(SitePermissionKind.allCases.filter(permissions.contains).map(\.rawValue) + otherPermissions, forKey: .permissions)
    try container.encode(grantedAt, forKey: .grantedAt)
  }
}

@Observable
public final class SiteStore {
  public static let suiteName = "ardia.phone.pages"
  static let sitesKey = "browsing.sites"
  static let permissionsKey = "browsing.sitePermissions"
  public static let siteLimit = 500
  public static let grantLimit = 200
  nonisolated static let longestHost = 253

  private struct StoredGrant {
    var text: String
    var grant: SiteGrant?
  }

  public private(set) var sites: [String: SiteEntry] = [:]
  public private(set) var grants: [SiteGrant] = []
  public private(set) var revision = 0
  private var privateSites: [String: SiteEntry] = [:]

  @ObservationIgnored private var storedSites: [String: Any] = [:]
  @ObservationIgnored private var storedGrants: [StoredGrant] = []
  @ObservationIgnored private let defaults: UserDefaults
  @ObservationIgnored private let now: () -> Date

  public init(
    defaults: UserDefaults = UserDefaults(suiteName: SiteStore.suiteName) ?? .standard, now: @escaping () -> Date = Date.init,
    storedEntries: (String) -> [String] = { SimpleAirTrafficMatcher().storedEntries(in: $0) }
  ) {
    self.defaults = defaults
    self.now = now
    if let data = defaults.data(forKey: Self.sitesKey) {
      storedSites = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? ["": String(decoding: data, as: UTF8.self)]
      for (host, value) in storedSites.sorted(by: { $0.key < $1.key }) {
        let key = Self.normalize(host)
        if !key.isEmpty, sites[key] == nil, let entry = Self.siteEntry(value), !entry.isEmpty { sites[key] = entry }
      }
    }
    if let data = defaults.data(forKey: Self.permissionsKey) {
      var seen = Set<String>()
      storedGrants = storedEntries(String(decoding: data, as: UTF8.self)).compactMap { text in
        guard let grant = try? JSONDecoder().decode(SiteGrant.self, from: Data(text.utf8)), !grant.origin.isEmpty else { return StoredGrant(text: text) }
        if !grant.permissions.isEmpty, !seen.insert(grant.origin).inserted { return nil }
        return StoredGrant(text: text, grant: grant)
      }
      grants = Self.shown(storedGrants)
    }
  }

  nonisolated public static func normalize(_ host: String) -> String {
    var key = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: ".").union(.whitespacesAndNewlines))
    while key.hasPrefix("www.") { key.removeFirst(4) }
    guard key.utf8.count <= longestHost, !key.contains(where: { $0 == "/" || $0 == " " }) else { return "" }
    return key
  }

  nonisolated public static func origin(scheme: String, host: String, port: Int?) -> String {
    let scheme = scheme.lowercased()
    let defaultPort = scheme == "https" ? 443 : scheme == "http" ? 80 : 0
    let base = "\(scheme)://\(host.lowercased())"
    guard let port, port != 0, port != defaultPort else { return base }
    return "\(base):\(port)"
  }

  public func entry(for host: String, isPrivate: Bool) -> SiteEntry {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return SiteEntry() }
    if isPrivate, let entry = privateSites[key] { return entry }
    return sites[key] ?? SiteEntry()
  }

  public func nightShade(for host: String, isPrivate: Bool, default fallback: SiteNightShade) -> SiteNightShade {
    entry(for: host, isPrivate: isPrivate).nightShade ?? fallback
  }

  public func setNightShade(_ mode: SiteNightShade?, for host: String, isPrivate: Bool) {
    update(host, isPrivate: isPrivate) { $0.nightShade = mode }
  }

  public func endPrivateBrowsing() {
    guard !privateSites.isEmpty else { return }
    privateSites.removeAll()
    revision += 1
  }

  public func update(_ host: String, isPrivate: Bool, _ change: (inout SiteEntry) -> Void) {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return }
    if isPrivate {
      var value = entry(for: key, isPrivate: true)
      let before = value
      change(&value)
      guard value != before else { return }
      privateSites[key] = value
      revision += 1
      return
    }
    var value = sites[key] ?? SiteEntry()
    let before = value
    change(&value)
    guard value != before else { return }
    var next = sites
    next[key] = value.isEmpty ? nil : value
    if next.count > max(Self.siteLimit, sites.count), let drop = next.keys.sorted().first(where: { $0 != key }) {
      next[drop] = nil
      storedSites = storedSites.filter { Self.normalize($0.key) != drop }
    }
    store(value, for: key)
    saveSites(next)
  }

  public func delete(_ host: String) {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return }
    let keptGrants = storedGrants.filter { entry in entry.grant.map { Self.normalize($0.host) != key } ?? true }
    if keptGrants.count != storedGrants.count { save(keptGrants) }
    let keptSites = storedSites.filter { Self.normalize($0.key) != key }
    guard keptSites.count != storedSites.count else { return }
    storedSites = keptSites
    saveSites(sites.filter { $0.key != key })
  }

  private func saveSites(_ next: [String: SiteEntry]) {
    sites = next
    revision += 1
    if let data = try? JSONSerialization.data(withJSONObject: storedSites, options: .sortedKeys) { defaults.set(data, forKey: Self.sitesKey) }
  }

  private func store(_ entry: SiteEntry, for key: String) {
    var fields: [String: Any] = [:]
    for host in storedSites.keys.sorted() where Self.normalize(host) == key {
      guard let stored = storedSites[host] as? [String: Any] else { continue }
      fields.merge(stored) { first, _ in first }
      storedSites[host] = nil
    }
    for name in Self.fields(Self.siteEntry(fields)).keys { fields[name] = nil }
    fields.merge(Self.fields(entry)) { $1 }
    if !fields.isEmpty { storedSites[key] = fields }
  }

  private static func siteEntry(_ value: Any) -> SiteEntry? {
    guard value is [String: Any], let data = try? JSONSerialization.data(withJSONObject: value) else { return nil }
    return try? JSONDecoder().decode(SiteEntry.self, from: data)
  }

  private static func fields(_ entry: SiteEntry?) -> [String: Any] {
    guard let entry, let data = try? JSONEncoder().encode(entry) else { return [:] }
    return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
  }

  public func permissions(for host: String) -> [SitePermissionKind] {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return [] }
    let granted = grants.filter { Self.normalize($0.host) == key }.reduce(into: Set<SitePermissionKind>()) { $0.formUnion($1.permissions) }
    return SitePermissionKind.allCases.filter(granted.contains)
  }

  public func allows(_ needed: Set<SitePermissionKind>, origin: String) -> Bool {
    guard !needed.isEmpty, let grant = grants.first(where: { $0.origin == origin }) else { return false }
    return needed.isSubset(of: grant.permissions)
  }

  public func allow(_ granted: Set<SitePermissionKind>, origin: String, host: String) {
    guard !granted.isEmpty, !origin.isEmpty, !Self.normalize(host).isEmpty else { return }
    var next = storedGrants
    let index = next.firstIndex { $0.grant?.origin == origin && $0.grant?.permissions.isEmpty == false } ?? next.firstIndex { $0.grant?.origin == origin }
    var grant = index.flatMap { next[$0].grant } ?? SiteGrant(origin: origin, host: host.lowercased(), permissions: [], grantedAt: now())
    grant.permissions.formUnion(granted)
    grant.grantedAt = now()
    guard let stored = Self.stored(grant) else { return }
    if let index { next[index] = stored } else { next.append(stored) }
    let shown = Self.shown(next)
    if shown.count > max(Self.grantLimit, grants.count), let oldest = shown.filter({ $0.origin != origin }).min(by: { $0.grantedAt < $1.grantedAt }) {
      next.removeAll { $0.grant == oldest }
    }
    save(next)
  }

  public func revoke(_ kind: SitePermissionKind?, host: String) {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return }
    var next = storedGrants.compactMap { entry -> StoredGrant? in
      guard var grant = entry.grant, Self.normalize(grant.host) == key else { return entry }
      let revoked = kind.map { [$0] } ?? grant.permissions
      guard !grant.permissions.isDisjoint(with: revoked) else { return entry }
      grant.permissions.subtract(revoked)
      return grant.permissions.isEmpty ? nil : Self.stored(grant)
    }
    let left = Self.shown(next)
    guard left != grants else { return }
    if !left.contains(where: { Self.normalize($0.host) == key }) {
      next.removeAll { $0.grant.map { Self.normalize($0.host) == key } ?? false }
    }
    save(next)
  }

  private func save(_ next: [StoredGrant]) {
    storedGrants = next
    grants = Self.shown(next)
    revision += 1
    defaults.set(Data("[\(next.map(\.text).joined(separator: ","))]".utf8), forKey: Self.permissionsKey)
  }

  private static func stored(_ grant: SiteGrant) -> StoredGrant? {
    (try? JSONEncoder().encode(grant)).map { StoredGrant(text: String(decoding: $0, as: UTF8.self), grant: grant) }
  }

  private static func shown(_ entries: [StoredGrant]) -> [SiteGrant] {
    sorted(entries.compactMap(\.grant).filter { !$0.permissions.isEmpty })
  }

  private static func sorted(_ list: [SiteGrant]) -> [SiteGrant] {
    list.sorted { $0.host == $1.host ? $0.origin < $1.origin : $0.host < $1.host }
  }
}
