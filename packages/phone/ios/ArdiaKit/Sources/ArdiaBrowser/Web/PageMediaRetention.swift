import Foundation

public enum PageMediaRetention {
  public struct Candidate: Sendable, Equatable {
    public var id: String
    public var audible: Bool
    public var startedAt: TimeInterval
    public var pausedAt: TimeInterval?

    public init(id: String, audible: Bool, startedAt: TimeInterval, pausedAt: TimeInterval?) {
      self.id = id
      self.audible = audible
      self.startedAt = startedAt
      self.pausedAt = pausedAt
    }
  }

  public struct Kept: Sendable, Equatable {
    public var audible: [String]
    public var paused: [String]
    public var nextExpiry: TimeInterval?
  }

  public struct FrameSlot: Sendable, Equatable {
    public var token: String
    public var isMainFrame: Bool
    public var updatedAt: TimeInterval
    public var reporting: Bool
    public var playing: Bool

    public init(token: String, isMainFrame: Bool, updatedAt: TimeInterval, reporting: Bool = true, playing: Bool = false) {
      self.token = token
      self.isMainFrame = isMainFrame
      self.updatedAt = updatedAt
      self.reporting = reporting
      self.playing = playing
    }
  }

  public static let pausedSlots = 2
  public static let pausedFor: TimeInterval = 600

  public static func kept(_ candidates: [Candidate], now: TimeInterval) -> Kept {
    let audible = candidates.filter(\.audible).sorted { $0.startedAt > $1.startedAt }.map(\.id)
    let fresh = candidates.filter { !$0.audible && now - ($0.pausedAt ?? now) < pausedFor }.sorted { ($0.pausedAt ?? 0) > ($1.pausedAt ?? 0) }
    let paused = fresh.prefix(pausedSlots)
    let nextExpiry = paused.compactMap(\.pausedAt).map { $0 + pausedFor }.min()
    return Kept(audible: Array(audible), paused: paused.map(\.id), nextExpiry: nextExpiry)
  }

  public static func evict(_ slots: [FrameSlot], keeping: String, limit: Int) -> [String] {
    guard limit > 0, slots.count > limit else { return [] }
    let ranked = slots
      .filter { $0.token != keeping }
      .sorted { a, b in
        if a.isMainFrame != b.isMainFrame { return !a.isMainFrame }
        if a.reporting != b.reporting { return !a.reporting }
        if a.playing != b.playing { return !a.playing }
        if a.updatedAt != b.updatedAt { return a.updatedAt < b.updatedAt }
        return a.token < b.token
      }
    return ranked.prefix(slots.count - limit).map(\.token)
  }
}
