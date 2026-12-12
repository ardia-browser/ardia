import ArdiaDesign
import Foundation
import Observation
#if canImport(UIKit)
import QuartzCore
import UIKit
#endif

@Observable
public final class DeckAnimator {
  public private(set) var value: Double
  @ObservationIgnored private var spring: SpringValue?
  @ObservationIgnored private var started: Double = 0
  @ObservationIgnored private var fade: (from: Double, to: Double, duration: Double)?
  @ObservationIgnored private var completion: (() -> Void)?
  @ObservationIgnored private let now: () -> Double
  @ObservationIgnored private let scale: Double
  @ObservationIgnored private var driver: FrameDriver?

  public init(_ value: Double = 0, scale: Double = 1, now: @escaping () -> Double = { MediaClock.now() }) {
    self.value = value
    self.scale = scale
    self.now = now
  }

  public var isAnimating: Bool { spring != nil || fade != nil }

  public var target: Double { spring?.target ?? fade?.to ?? value }

  public var velocity: Double {
    guard let spring else { return 0 }
    return spring.velocity(at: now() - started)
  }

  public func set(_ value: Double) {
    stop()
    self.value = value
  }

  @discardableResult
  public func stop() -> Double {
    if let spring { value = spring.value(at: now() - started) }
    spring = nil
    fade = nil
    completion = nil
    driver?.stop()
    return value
  }

  public func animate(to target: Double, velocity: Double = 0, token: SpringToken, completion: (() -> Void)? = nil) {
    let current = presented
    spring = SpringValue(from: current, target: target, velocity: velocity, token: token)
    fade = nil
    started = now()
    self.completion = completion
    run()
  }

  public func ease(to target: Double, duration: Double, completion: (() -> Void)? = nil) {
    let current = presented
    spring = nil
    fade = (current, target, max(duration, 0.001))
    started = now()
    self.completion = completion
    run()
  }

  public var presented: Double {
    if let spring { return spring.value(at: now() - started) }
    if let fade {
      let t = min(max((now() - started) / fade.duration, 0), 1)
      let eased = 1 - pow(1 - t, 3)
      return fade.from + (fade.to - fade.from) * eased
    }
    return value
  }

  public func tick() {
    let elapsed = now() - started
    if let spring {
      if spring.isSettled(at: elapsed, scale: scale) {
        finish(at: spring.target)
      } else {
        value = spring.value(at: elapsed)
      }
    } else if let fade {
      if elapsed >= fade.duration {
        finish(at: fade.to)
      } else {
        value = presented
      }
    }
  }

  private func finish(at target: Double) {
    value = target
    spring = nil
    fade = nil
    driver?.stop()
    let done = completion
    completion = nil
    done?()
  }

  private func run() {
    if driver == nil { driver = FrameDriver { [weak self] in self?.tick() } }
    driver?.start()
  }
}

nonisolated public enum MediaClock {
  public static func now() -> Double {
    #if canImport(UIKit)
    CACurrentMediaTime()
    #else
    ProcessInfo.processInfo.systemUptime
    #endif
  }
}

@MainActor
final class FrameDriver {
  private let step: () -> Void
  #if canImport(UIKit)
  private var link: CADisplayLink?
  private var proxy: FrameProxy?
  #endif

  init(step: @escaping () -> Void) {
    self.step = step
  }

  func start() {
    #if canImport(UIKit)
    guard link == nil else { return }
    let proxy = FrameProxy(step: step)
    let link = CADisplayLink(target: proxy, selector: #selector(FrameProxy.fire))
    link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
    link.add(to: .main, forMode: .common)
    self.proxy = proxy
    self.link = link
    #endif
  }

  func stop() {
    #if canImport(UIKit)
    link?.invalidate()
    link = nil
    proxy = nil
    #endif
  }
}

#if canImport(UIKit)
@MainActor
final class FrameProxy: NSObject {
  let step: () -> Void

  init(step: @escaping () -> Void) {
    self.step = step
  }

  @objc func fire() {
    step()
  }
}
#endif
