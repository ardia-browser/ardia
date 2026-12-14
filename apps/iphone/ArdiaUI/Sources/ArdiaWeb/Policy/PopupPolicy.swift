import Foundation

nonisolated public struct PopupGate: Hashable, Sendable {
  public static let window: TimeInterval = 10
  public static let limit = 3

  private var opened: [TimeInterval] = []

  public init() {}

  public mutating func admit(at now: TimeInterval) -> Bool {
    opened.removeAll { now - $0 >= Self.window || $0 > now }
    guard opened.count < Self.limit else { return false }
    opened.append(now)
    return true
  }
}

nonisolated public struct BlockedPopupPolicy: Hashable, Sendable {
  public enum Decision: Hashable, Sendable {
    case ask(URL)
    case open(URL)
    case ignore
  }

  public static let longestReport = 4096

  private var document = 0
  private var asking = false
  private var declined = false

  public init() {}

  public static func target(_ reported: Any, page: URL?) -> URL? {
    guard let text = reported as? String, text.utf8.count <= longestReport, let page else { return nil }
    let resolved = text.isEmpty ? nil : URL(string: text, relativeTo: page)?.absoluteURL
    guard let resolved, NavigationPolicy.isWebPage(resolved), resolved.host()?.isEmpty == false else { return nil }
    return resolved
  }

  public mutating func documentChanged() {
    document &+= 1
    asking = false
    declined = false
  }

  public mutating func blocked(_ target: URL, isAllowed: Bool) -> Decision {
    if isAllowed { return .open(target) }
    guard !asking, !declined else { return .ignore }
    asking = true
    return .ask(target)
  }

  public mutating func answered(allowed: Bool) {
    asking = false
    if !allowed { declined = true }
  }
}

nonisolated public struct SessionPopupSites: Hashable, Sendable {
  private struct Key: Hashable, Sendable {
    let host: String
    let isPrivate: Bool
  }

  private var allowed: Set<Key> = []

  public init() {}

  public func allows(host: String, isPrivate: Bool) -> Bool {
    allowed.contains(Key(host: host.lowercased(), isPrivate: isPrivate))
  }

  public mutating func allow(host: String, isPrivate: Bool) {
    guard !host.isEmpty else { return }
    allowed.insert(Key(host: host.lowercased(), isPrivate: isPrivate))
  }

  public mutating func forgetPrivate() {
    allowed = allowed.filter { !$0.isPrivate }
  }
}
