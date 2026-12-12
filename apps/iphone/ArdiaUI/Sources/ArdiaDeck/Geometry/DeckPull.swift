import CoreGraphics
import Foundation

nonisolated public enum DeckPull {
  public static let minReach: CGFloat = 80
  public static let travelShare: CGFloat = 0.34
  public static let overshoot: CGFloat = 0.35
  public static let landsTravel: CGFloat = 90
  public static let flick: CGFloat = 900
  public static let flickTravel: CGFloat = 16
  public static let back: CGFloat = 250
  public static let maxSpeed: CGFloat = 14
  public static let hurryResponse: Double = 0.07

  public struct Target: Hashable, Sendable {
    public let screen: CGSize
    public let card: CGRect
    public let corner: CGFloat
    public let screenCorner: CGFloat
    public let reach: CGFloat
    public let pull: CGFloat

    public init(screen: CGSize, card: CGRect, corner: CGFloat, screenCorner: CGFloat) {
      self.screen = screen
      self.card = card
      self.corner = corner
      self.screenCorner = screenCorner
      reach = max(screen.height - card.maxY, DeckPull.minReach)
      pull = max(reach, screen.height * DeckPull.travelShare)
    }
  }

  public static func shrink(travel: CGFloat, pull: CGFloat) -> CGFloat {
    let raw = max(travel, 0) / max(pull, 1)
    if raw <= 1 { return raw }
    return 1 + overshoot * (1 - exp(-(raw - 1) / overshoot))
  }

  public static func lands(travel: CGFloat, velocityY: CGFloat) -> Bool {
    if velocityY >= back { return false }
    if travel >= landsTravel { return true }
    return -velocityY >= flick && travel >= flickTravel
  }

  public static func speed(velocityY: CGFloat, pull: CGFloat) -> CGFloat {
    min(max(-velocityY / max(pull, 1), -maxSpeed), maxSpeed)
  }

  public static func rise(shrink: CGFloat, reach: CGFloat) -> CGFloat {
    max(shrink - 1, 0) * reach
  }
}
