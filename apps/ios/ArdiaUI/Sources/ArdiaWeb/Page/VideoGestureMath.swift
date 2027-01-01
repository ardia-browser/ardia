import CoreGraphics
import Foundation

nonisolated public struct VideoClock: Equatable, Sendable {
  public var position: Double
  public var duration: Double
  public var load: Double

  public init?(_ value: Any?) {
    guard let fields = value as? [Any], fields.count == 3, let position = MediaReport.number(fields[0]), let duration = MediaReport.number(fields[1]),
      let load = MediaReport.number(fields[2]), duration > 0, duration <= MediaReport.longestDuration else { return nil }
    self.position = min(max(position, 0), duration)
    self.duration = duration
    self.load = load
  }

  public func target(travelled: CGFloat, width: CGFloat) -> Double {
    guard width > 0 else { return position }
    return min(duration, max(0, position + travelled / width * min(180, max(30, duration))))
  }
}

nonisolated struct VideoBrightness: Hashable {
  private static let dimmest: CGFloat = 0.01
  private var before: CGFloat?
  private var chosen: CGFloat?
  private var isAway = false

  mutating func chose(_ level: CGFloat, over current: CGFloat) -> CGFloat? {
    guard !isAway else { return nil }
    before = before ?? current
    chosen = max(Self.dimmest, level)
    return chosen
  }

  mutating func left() -> CGFloat? {
    guard !isAway else { return nil }
    isAway = true
    return before
  }

  mutating func returned(to current: CGFloat) -> CGFloat? {
    guard isAway else { return nil }
    isAway = false
    guard let before, abs(current - before) < 0.01 else {
      self = VideoBrightness()
      return nil
    }
    return chosen
  }

  mutating func ended() -> CGFloat? {
    defer { self = VideoBrightness() }
    return isAway ? nil : before
  }
}

nonisolated public enum VideoGesture: Equatable, Sendable {
  case brightness
  case volume
  case seek

  public static let edge: CGFloat = 32
  static let sideShare: CGFloat = 0.4
  static let travelShare: CGFloat = 0.8
  static let lean: CGFloat = 1.2

  public static func begins(at start: CGPoint, velocity: CGPoint, in size: CGSize) -> VideoGesture? {
    guard CGRect(origin: .zero, size: size).insetBy(dx: edge, dy: edge).contains(start) else { return nil }
    if abs(velocity.x) > abs(velocity.y) * lean { return .seek }
    guard abs(velocity.y) > abs(velocity.x) * lean else { return nil }
    if start.x < size.width * sideShare { return .brightness }
    return start.x > size.width * (1 - sideShare) ? .volume : nil
  }

  public static func level(from start: CGFloat, travelled: CGFloat, height: CGFloat) -> CGFloat {
    guard height > 0 else { return start }
    return min(1, max(0, start - travelled / (height * travelShare)))
  }

  public static func time(_ seconds: Double) -> String {
    let whole = Int(max(0, seconds).rounded())
    let rest = String(format: "%02d", whole % 60)
    return whole < 3600 ? "\(whole / 60):\(rest)" : "\(whole / 3600):\(String(format: "%02d", whole % 3600 / 60)):\(rest)"
  }

  public static func change(_ seconds: Double) -> String {
    (seconds < 0 ? "−" : "+") + time(seconds.magnitude)
  }
}
