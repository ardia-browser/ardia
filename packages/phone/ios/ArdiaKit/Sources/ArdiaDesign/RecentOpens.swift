import Foundation

public struct RecentOpens: Equatable, Sendable {
  public static let window: TimeInterval = 10
  public static let limit = 16

  private var opened: [(id: UUID, at: Date)] = []

  public init() {}

  public mutating func admit(_ id: UUID, now: Date) -> Bool {
    opened.removeAll { now.timeIntervalSince($0.at) >= Self.window || $0.at > now }
    if opened.contains(where: { $0.id == id }) { return false }
    opened.append((id, now))
    if opened.count > Self.limit { opened.removeFirst(opened.count - Self.limit) }
    return true
  }

  public static func == (left: RecentOpens, right: RecentOpens) -> Bool {
    left.opened.elementsEqual(right.opened) { $0.id == $1.id && $0.at == $1.at }
  }
}
