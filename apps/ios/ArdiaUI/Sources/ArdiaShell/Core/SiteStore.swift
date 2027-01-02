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
    let raw = (try? container.decode([String].self, forKey: .permissions)) ?? []
    permissions = Set(raw.compactMap(SitePermissionKind.init(rawValue:)))
    grantedAt = (try? container.decode(Date.self, forKey: .grantedAt)) ?? .distantPast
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

  private struct GrantEntry {
    var text: String
    var grant: SiteGrant?
    var futureOrigin: String? = nil
    var unknownPermissions: [String] = []
  }

  private struct RawSiteGrant: Codable {
    var origin: String
    var host: String
    var permissions: [String]
    var grantedAt: Date?
  }

  public private(set) var sites: [String: SiteEntry]
  public private(set) var grants: [SiteGrant]
  public private(set) var revision = 0
  private var privateSites: [String: SiteEntry] = [:]

  @ObservationIgnored private var keptSiteEntries: [String: String]
  @ObservationIgnored private var grantEntries: [GrantEntry]
  @ObservationIgnored private let defaults: UserDefaults
  @ObservationIgnored private let now: () -> Date

  public init(
    defaults: UserDefaults = UserDefaults(suiteName: SiteStore.suiteName) ?? .standard,
    now: @escaping () -> Date = Date.init,
    storedEntries: (String) -> [String] = SiteStore.splitEntries
  ) {
    self.defaults = defaults
    self.now = now
    let decoder = JSONDecoder()
    let loadedSites = Self.loadSites(from: defaults.data(forKey: Self.sitesKey), decoder: decoder)
    sites = loadedSites.0
    keptSiteEntries = loadedSites.1
    let loadedGrants = Self.loadGrants(from: defaults.data(forKey: Self.permissionsKey), decoder: decoder, storedEntries: storedEntries)
    grantEntries = loadedGrants
    grants = Self.shownGrants(loadedGrants)
  }

  nonisolated public static func splitEntries(_ text: String) -> [String] {
    guard !text.allSatisfy(\.isWhitespace) else { return [] }
    let list = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [Any] ?? [text]
    return list.compactMap { entry in
      (try? JSONSerialization.data(withJSONObject: entry, options: [.fragmentsAllowed, .sortedKeys, .withoutEscapingSlashes])).map { String(decoding: $0, as: UTF8.self) }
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
    if next.count > Self.siteLimit, let drop = next.keys.sorted().first(where: { $0 != key }) { next[drop] = nil }
    saveSites(next)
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
    var next = grantEntries
    let visible = Array(next.indices.filter { next[$0].grant != nil }.prefix(Self.grantLimit))
    if let existing = next.firstIndex(where: { $0.grant?.origin == origin }), var grant = next[existing].grant {
      grant.permissions.formUnion(granted)
      grant.grantedAt = now()
      let unknown = next[existing].unknownPermissions
      guard let text = Self.encodeGrant(grant, unknownPermissions: unknown) else { return }
      let entry = GrantEntry(text: text, grant: grant, unknownPermissions: unknown)
      if visible.contains(existing) {
        next[existing] = entry
      } else {
        next.remove(at: existing)
        if let oldest = visible.min(by: { next[$0].grant!.grantedAt < next[$1].grant!.grantedAt }) {
          next[oldest] = entry
        } else {
          next.append(entry)
        }
      }
    } else {
      var unknown: [String] = []
      for item in next where item.grant == nil && item.futureOrigin == origin {
        for name in item.unknownPermissions where !unknown.contains(name) {
          unknown.append(name)
        }
      }
      let grant = SiteGrant(origin: origin, host: host.lowercased(), permissions: granted, grantedAt: now())
      guard let text = Self.encodeGrant(grant, unknownPermissions: unknown) else { return }
      let entry = GrantEntry(text: text, grant: grant, unknownPermissions: unknown)
      next.removeAll { $0.grant == nil && $0.futureOrigin == origin }
      let remainingVisible = Array(next.indices.filter { next[$0].grant != nil }.prefix(Self.grantLimit))
      if remainingVisible.count >= Self.grantLimit,
        let oldest = remainingVisible.min(by: { next[$0].grant!.grantedAt < next[$1].grant!.grantedAt })
      {
        next[oldest] = entry
      } else {
        next.append(entry)
      }
    }
    saveGrants(next)
  }

  public func revoke(_ kind: SitePermissionKind?, host: String) {
    let key = Self.normalize(host)
    guard !key.isEmpty else { return }
    let visible = Set(grantEntries.indices.filter { grantEntries[$0].grant != nil }.prefix(Self.grantLimit))
    var changed = false
    var next: [GrantEntry] = []
    next.reserveCapacity(grantEntries.count)
    for (index, entry) in grantEntries.enumerated() {
      guard visible.contains(index), var grant = entry.grant, Self.normalize(grant.host) == key else {
        next.append(entry)
        continue
      }
      let before = grant.permissions
      if let kind { grant.permissions.remove(kind) } else { grant.permissions.removeAll() }
      guard grant.permissions != before else {
        next.append(entry)
        continue
      }
      changed = true
      if grant.permissions.isEmpty {
        if !entry.unknownPermissions.isEmpty, let text = Self.encodeGrant(grant, unknownPermissions: entry.unknownPermissions) {
          next.append(GrantEntry(text: text, grant: nil, futureOrigin: grant.origin, unknownPermissions: entry.unknownPermissions))
        }
      } else if let text = Self.encodeGrant(grant, unknownPermissions: entry.unknownPermissions) {
        next.append(GrantEntry(text: text, grant: grant, unknownPermissions: entry.unknownPermissions))
      }
    }
    guard changed else { return }
    saveGrants(next)
  }

  private func saveSites(_ next: [String: SiteEntry]) {
    sites = next
    revision += 1
    keptSiteEntries = keptSiteEntries.filter { key, _ in next[Self.normalize(key)] == nil }
    let encoder = JSONEncoder()
    var pairs = keptSiteEntries
    for (host, entry) in next {
      if let data = try? encoder.encode(entry) {
        pairs[host] = String(decoding: data, as: UTF8.self)
      }
    }
    let body = pairs.keys.sorted().compactMap { key -> String? in
      guard let keyData = try? encoder.encode(key), let value = pairs[key] else { return nil }
      return "\(String(decoding: keyData, as: UTF8.self)):\(value)"
    }.joined(separator: ",")
    defaults.set(Data("{\(body)}".utf8), forKey: Self.sitesKey)
  }

  private func saveGrants(_ next: [GrantEntry]) {
    grantEntries = next
    grants = Self.shownGrants(next)
    revision += 1
    defaults.set(Data("[\(next.map(\.text).joined(separator: ","))]".utf8), forKey: Self.permissionsKey)
  }

  private static func loadSites(from data: Data?, decoder: JSONDecoder) -> ([String: SiteEntry], [String: String]) {
    guard let data, let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return ([:], [:]) }
    var clean: [String: SiteEntry] = [:]
    var kept: [String: String] = [:]
    for rawHost in object.keys.sorted() {
      guard let rawValue = object[rawHost],
        let valueData = try? JSONSerialization.data(withJSONObject: rawValue, options: [.fragmentsAllowed, .sortedKeys, .withoutEscapingSlashes])
      else { continue }
      let valueText = String(decoding: valueData, as: UTF8.self)
      let key = normalize(rawHost)
      if !key.isEmpty, rawValue is [String: Any], let entry = try? decoder.decode(SiteEntry.self, from: valueData), !entry.isEmpty {
        if clean[key] == nil, clean.count < siteLimit {
          clean[key] = entry
        } else if clean[key] == nil {
          kept[rawHost] = valueText
        }
      } else {
        kept[rawHost] = valueText
      }
    }
    return (clean, kept)
  }

  private static func loadGrants(from data: Data?, decoder: JSONDecoder, storedEntries: (String) -> [String]) -> [GrantEntry] {
    guard let data else { return [] }
    var seen = Set<String>()
    return storedEntries(String(decoding: data, as: UTF8.self)).compactMap { text in
      guard let raw = try? decoder.decode(RawSiteGrant.self, from: Data(text.utf8)), !raw.origin.isEmpty else {
        return GrantEntry(text: text, grant: nil)
      }
      let known = Set(raw.permissions.compactMap(SitePermissionKind.init(rawValue:)))
      let unknown = raw.permissions.filter { SitePermissionKind(rawValue: $0) == nil }
      if known.isEmpty {
        if !unknown.isEmpty {
          return GrantEntry(text: text, grant: nil, futureOrigin: raw.origin, unknownPermissions: unknown)
        }
        return GrantEntry(text: text, grant: nil)
      }
      guard seen.insert(raw.origin).inserted else { return nil }
      let grant = SiteGrant(origin: raw.origin, host: raw.host, permissions: known, grantedAt: raw.grantedAt ?? .distantPast)
      return GrantEntry(text: text, grant: grant, unknownPermissions: unknown)
    }
  }

  private static func shownGrants(_ entries: [GrantEntry]) -> [SiteGrant] {
    sorted(Array(entries.compactMap(\.grant).prefix(grantLimit)))
  }

  private static func encodeGrant(_ grant: SiteGrant, unknownPermissions: [String]) -> String? {
    let permissions = SitePermissionKind.allCases.filter(grant.permissions.contains).map(\.rawValue) + unknownPermissions
    let raw = RawSiteGrant(origin: grant.origin, host: grant.host, permissions: permissions, grantedAt: grant.grantedAt)
    return (try? JSONEncoder().encode(raw)).map { String(decoding: $0, as: UTF8.self) }
  }

  private static func sorted(_ list: [SiteGrant]) -> [SiteGrant] {
    list.sorted { $0.host == $1.host ? $0.origin < $1.origin : $0.host < $1.host }
  }
}
