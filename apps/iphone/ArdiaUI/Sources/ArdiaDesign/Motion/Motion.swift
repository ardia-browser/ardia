import SwiftUI

nonisolated public struct SpringToken: Hashable, Sendable {
  public let response: Double
  public let damping: Double

  public init(response: Double, damping: Double) {
    self.response = response
    self.damping = damping
  }

  public var spring: Spring { Spring(response: response, dampingRatio: damping) }

  public var animation: Animation { .spring(response: response, dampingFraction: damping) }

  public func animation(initialVelocity: Double) -> Animation {
    .interpolatingSpring(spring, initialVelocity: initialVelocity)
  }

  public var stiffness: Double {
    let omega = 2 * Double.pi / response
    return omega * omega
  }

  public var dampingCoefficient: Double { 2 * damping * stiffness.squareRoot() }

  public var bounce: Double? { damping <= 1 ? 1 - damping : nil }
}

nonisolated public struct CurveToken: Hashable, Sendable {
  public let x1: Double
  public let y1: Double
  public let x2: Double
  public let y2: Double
  public let duration: Double

  public init(_ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double, duration: Double) {
    self.x1 = x1
    self.y1 = y1
    self.x2 = x2
    self.y2 = y2
    self.duration = duration
  }

  public var animation: Animation { .timingCurve(x1, y1, x2, y2, duration: duration) }

  public func with(duration: Double) -> CurveToken { CurveToken(x1, y1, x2, y2, duration: duration) }
}

nonisolated public enum Motion {
  public static let settle = SpringToken(response: 0.26, damping: 1)
  public static let cardMove = SpringToken(response: 0.28, damping: 1)
  public static let deckEnter = SpringToken(response: 0.32, damping: 0.88)
  public static let pullLand = SpringToken(response: 0.28, damping: 0.92)
  public static let pullFollow = SpringToken(response: 0.12, damping: 1)
  public static let cardFlyAway = SpringToken(response: 0.32, damping: 1)
  public static let gridReflow = SpringToken(response: 0.22, damping: 1)
  public static let crossfade = SpringToken(response: 0.18, damping: 1)
  public static let sheetIn = SpringToken(response: 0.39, damping: 1)
  public static let sheetOut = SpringToken(response: 0.32, damping: 1)
  public static let toast = SpringToken(response: 0.3, damping: 1)

  public static let glassMaterializeDuration = 0.3
  public static let glassMaterialize = Animation.spring(duration: glassMaterializeDuration, bounce: 0)
  public static let glassFade = Animation.linear(duration: 0.15)
  public static let surfaceFade = Animation.easeOut(duration: 0.15)
  public static let barCollapseReduced = CurveToken(0, 0, 0.58, 1, duration: 0.2)
  public static let depart = CurveToken(0.2, 0, 0, 1, duration: 0.2)
  public static let startContentHide = CurveToken(0.2, 0, 0, 1, duration: 0.36)

  public static let reducedFade = Animation.easeOut(duration: 0.15)
  public static let reducedLongFade = Animation.easeOut(duration: 0.2)

  public static func animation(_ token: SpringToken, reduceMotion: Bool) -> Animation {
    reduceMotion ? reducedFade : token.animation
  }

  public static func relativeVelocity(_ velocity: Double, over distance: Double) -> Double {
    guard distance.isFinite, velocity.isFinite, abs(distance) > 0.001 else { return 0 }
    return min(max(velocity / distance, -30), 30)
  }
}

nonisolated public enum PressTiming {
  public static let down = CurveToken(0.23, 1, 0.32, 1, duration: 0.09)
  public static let up = CurveToken(0.23, 1, 0.32, 1, duration: 0.14)
  public static let minimumHold: Duration = .milliseconds(90)
  public static let cancelDrift: CGFloat = 10
}
