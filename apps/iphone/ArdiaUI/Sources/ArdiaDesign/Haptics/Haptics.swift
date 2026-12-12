import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

@Observable
public final class Haptics {
  public var isEnabled = true

  @ObservationIgnored private var limiter = HapticRateLimiter()
  @ObservationIgnored private let now: () -> ContinuousClock.Instant
  @ObservationIgnored public private(set) var played: [HapticEvent] = []
  @ObservationIgnored private let recordsPlayed: Bool

  #if canImport(UIKit)
  @ObservationIgnored private let selection = UISelectionFeedbackGenerator()
  @ObservationIgnored private let rigid = UIImpactFeedbackGenerator(style: .rigid)
  @ObservationIgnored private let soft = UIImpactFeedbackGenerator(style: .soft)
  @ObservationIgnored private let light = UIImpactFeedbackGenerator(style: .light)
  @ObservationIgnored private let medium = UIImpactFeedbackGenerator(style: .medium)
  @ObservationIgnored private let notification = UINotificationFeedbackGenerator()
  #endif

  public init(now: @escaping () -> ContinuousClock.Instant = { .now }, recordsPlayed: Bool = false) {
    self.now = now
    self.recordsPlayed = recordsPlayed
  }

  public func prepare(_ event: HapticEvent) {
    guard isEnabled else { return }
    #if canImport(UIKit)
    switch event {
    case .detent: selection.prepare()
    case .thresholdArm: rigid.prepare()
    case .thresholdDisarm: soft.prepare()
    case .land: light.prepare()
    case .lift: medium.prepare()
    case .success, .warning, .error: notification.prepare()
    }
    #endif
  }

  @discardableResult
  public func play(_ event: HapticEvent) -> Bool {
    guard isEnabled, limiter.admit(event, at: now()) else { return false }
    if recordsPlayed { played.append(event) }
    #if canImport(UIKit)
    switch event {
    case .detent: selection.selectionChanged()
    case .thresholdArm: rigid.impactOccurred(intensity: 0.7)
    case .thresholdDisarm: soft.impactOccurred(intensity: 0.4)
    case .land: light.impactOccurred(intensity: 1)
    case .lift: medium.impactOccurred(intensity: 0.8)
    case .success: notification.notificationOccurred(.success)
    case .warning: notification.notificationOccurred(.warning)
    case .error: notification.notificationOccurred(.error)
    }
    #endif
    return true
  }
}

extension EnvironmentValues {
  @Entry public var haptics: Haptics? = nil
}
