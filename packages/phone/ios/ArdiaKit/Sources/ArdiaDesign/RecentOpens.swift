import Foundation

public struct RecentOpens: Equatable, Sendable {
  public static let window: TimeInterval = 10
  public static let limit = 16

  private var opened: [(url: String, at: Date)] = []

  public init() {}

  public mutating func admit(_ url: String, source: String?, now: Date) -> Bool {
    guard source == "share" else { return true }
    opened.removeAll { now.timeIntervalSince($0.at) >= Self.window || $0.at > now }
    if opened.contains(where: { $0.url == url }) { return false }
    opened.append((url, now))
    if opened.count > Self.limit { opened.removeFirst(opened.count - Self.limit) }
    return true
  }

  public static func == (left: RecentOpens, right: RecentOpens) -> Bool {
    left.opened.elementsEqual(right.opened) { $0.url == $1.url && $0.at == $1.at }
  }
}
