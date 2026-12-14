import Foundation

nonisolated struct AppLinkMisses: Sendable {
  static let lifetime: Duration = .seconds(600)
  static let limit = 256

  private var misses: [String: ContinuousClock.Instant] = [:]

  func contains(_ host: String, at now: ContinuousClock.Instant) -> Bool {
    guard let missed = misses[host] else { return false }
    return now - missed < Self.lifetime
  }

  mutating func insert(_ host: String, at now: ContinuousClock.Instant) {
    if misses.count >= Self.limit {
      misses = misses.filter { now - $0.value < Self.lifetime }
      if misses.count >= Self.limit, let oldest = misses.min(by: { $0.value < $1.value })?.key { misses[oldest] = nil }
    }
    misses[host] = now
  }
}
