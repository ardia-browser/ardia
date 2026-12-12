import CoreGraphics
import Foundation

nonisolated public enum BarGestureKind: Hashable, Sendable {
  case undecided
  case pager
  case deckPull
  case none
}

nonisolated public enum BarGestureRules {
  public static let pagerSlop: CGFloat = 14
  public static let pullSlop: CGFloat = 22
  public static let failSlop: CGFloat = 14

  public static func classify(translation: CGSize, pullEnabled: Bool, pagerEnabled: Bool) -> BarGestureKind {
    let dx = abs(translation.width)
    let up = -translation.height
    if pagerEnabled, dx >= pagerSlop, dx > abs(translation.height) { return .pager }
    if pullEnabled, up >= pullSlop, up > dx { return .deckPull }
    let pagerFailed = !pagerEnabled || abs(translation.height) >= failSlop
    let pullFailed = !pullEnabled || translation.height >= failSlop || dx >= failSlop
    if pagerFailed, pullFailed { return .none }
    return .undecided
  }
}

nonisolated public enum PagerPhysics {
  public static let maximumVelocity: CGFloat = 4000
  public static let projection: CGFloat = 0.12
  public static let opposingTolerance: CGFloat = 240
  public static let rubberReach: CGFloat = 60
  public static let parallax: CGFloat = 0.3
  public static let outgoingScale: CGFloat = 0.92
  public static let outgoingDim: CGFloat = 0.32
  public static let edgeShrink: CGFloat = 0.03

  public static func rubberBand(_ distance: CGFloat) -> CGFloat {
    let magnitude = rubberReach * (1 - 1 / (abs(distance) / rubberReach + 1))
    return distance < 0 ? -magnitude : magnitude
  }

  public static func commits(offset: CGFloat, velocity: CGFloat, span: CGFloat) -> Bool {
    guard span > 0, offset != 0 else { return false }
    let clamped = min(max(velocity, -maximumVelocity), maximumVelocity)
    let projected = offset + clamped * projection
    guard abs(projected) > span / 2 else { return false }
    let opposes = (offset > 0 && clamped < -opposingTolerance) || (offset < 0 && clamped > opposingTolerance)
    return !opposes
  }

  public static func progress(offset: CGFloat, span: CGFloat) -> CGFloat {
    guard span > 0 else { return 0 }
    return min(abs(offset) / span, 1)
  }
}

nonisolated public enum DeckPullRules {
  public static let landTravel: CGFloat = 90
  public static let flickVelocity: CGFloat = 900
  public static let flickTravel: CGFloat = 16
  public static let downVeto: CGFloat = 250
  public static let pullDistance: CGFloat = 260
  public static let overshoot: CGFloat = 0.35
  public static let glyphFade: ClosedRange<CGFloat> = 8...44

  public static func lands(travel: CGFloat, upwardVelocity: CGFloat) -> Bool {
    if upwardVelocity <= -downVeto { return false }
    if travel >= landTravel { return true }
    return upwardVelocity >= flickVelocity && travel >= flickTravel
  }

  public static func progress(travel: CGFloat) -> CGFloat {
    let raw = max(travel, 0) / pullDistance
    guard raw > 1 else { return raw }
    return 1 + (raw - 1) * overshoot
  }

  public static func glyphOpacity(rise: CGFloat) -> CGFloat {
    let share = (rise - glyphFade.lowerBound) / (glyphFade.upperBound - glyphFade.lowerBound)
    return 1 - min(max(share, 0), 1)
  }
}
