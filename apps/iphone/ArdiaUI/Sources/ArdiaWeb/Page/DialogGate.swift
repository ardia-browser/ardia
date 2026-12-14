import Foundation

nonisolated public struct DialogGate: Hashable, Sendable {
  public enum Decision: Hashable, Sendable {
    case show(offersBlock: Bool)
    case suppress
  }

  public static let shownBeforeOffer = 2

  private var shown = 0
  private var blocked = false

  public init() {}

  public var isBlocked: Bool { blocked }

  public static func shownHost(frameHost: String, isMainFrame: Bool) -> String? {
    guard !isMainFrame else { return frameHost }
    return frameHost.isEmpty ? nil : frameHost
  }

  public mutating func request() -> Decision {
    guard !blocked else { return .suppress }
    shown += 1
    return .show(offersBlock: shown > Self.shownBeforeOffer)
  }

  public mutating func block() {
    blocked = true
  }

  public mutating func documentChanged() {
    shown = 0
    blocked = false
  }
}
