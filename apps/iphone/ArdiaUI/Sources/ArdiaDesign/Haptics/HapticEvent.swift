import SwiftUI

nonisolated public enum HapticEvent: String, CaseIterable, Sendable {
  case detent
  case thresholdArm
  case thresholdDisarm
  case land
  case lift
  case success
  case warning
  case error

  public var minimumInterval: Duration {
    self == .detent ? .milliseconds(35) : .milliseconds(80)
  }

  public var sensoryFeedback: SensoryFeedback {
    switch self {
    case .detent: .selection
    case .thresholdArm: .impact(flexibility: .rigid, intensity: 0.7)
    case .thresholdDisarm: .impact(flexibility: .soft, intensity: 0.4)
    case .land: .impact(weight: .light)
    case .lift: .impact(weight: .medium, intensity: 0.8)
    case .success: .success
    case .warning: .warning
    case .error: .error
    }
  }
}

nonisolated public struct HapticRateLimiter: Sendable {
  private var lastFired: [HapticEvent: ContinuousClock.Instant] = [:]

  public init() {}

  public mutating func admit(_ event: HapticEvent, at now: ContinuousClock.Instant) -> Bool {
    if let last = lastFired[event], now - last < event.minimumInterval { return false }
    lastFired[event] = now
    return true
  }
}
