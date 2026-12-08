import Foundation

struct PageLoadingTiming: Equatable {
  var start: Double = 0.22
  var advance: Double = 0.35
  var creep: Double = 7
  var finish: Double = 0.14
  var hold: Double = 0.12
  var fade: Double = 0.24

  static let standard = PageLoadingTiming()
}

struct PageLoadingMotion: Equatable {
  enum Phase: Equatable {
    case idle
    case loading
    case finishing
  }

  enum Step: Equatable {
    case rest(fill: Double, shown: Bool)
    case start(to: Double, creep: Double)
    case advance(to: Double, creep: Double)
    case resume(to: Double, creep: Double)
    case finish
  }

  static let startShare = 0.08
  static let creepCeiling = 0.9
  static let creepReach = 0.3

  private(set) var phase: Phase = .idle
  private(set) var target: Double = 0

  static func unit(_ value: Double) -> Double {
    value.isFinite ? min(max(value, 0), 1) : 0
  }

  static func creep(from target: Double, reduced: Bool) -> Double {
    guard !reduced, target < creepCeiling else { return target }
    return target + (creepCeiling - target) * creepReach
  }

  static func resumed(presented: Double, to: Double, creep: Double, reduced: Bool) -> (to: Double, creep: Double) {
    let start = max(unit(presented), to)
    return (start, max(creep, Self.creep(from: start, reduced: reduced)))
  }

  mutating func show(loading: Bool, progress: Double) -> Step {
    guard loading else {
      phase = .idle
      target = 0
      return .rest(fill: 0, shown: false)
    }
    phase = .loading
    target = max(Self.unit(progress), Self.startShare)
    return .rest(fill: target, shown: true)
  }

  mutating func began(progress: Double, reduced: Bool) -> Step {
    if phase == .loading { return progressed(progress, reduced: reduced) ?? .advance(to: target, creep: Self.creep(from: target, reduced: reduced)) }
    let wasFinishing = phase == .finishing
    phase = .loading
    target = Self.startShare
    let creep = Self.creep(from: target, reduced: reduced)
    return wasFinishing ? .resume(to: target, creep: creep) : .start(to: target, creep: creep)
  }

  mutating func progressed(_ progress: Double, reduced: Bool) -> Step? {
    guard phase == .loading else { return nil }
    let next = Self.unit(progress)
    guard next > target else { return nil }
    target = next
    return .advance(to: target, creep: Self.creep(from: target, reduced: reduced))
  }

  mutating func ended() -> Step? {
    guard phase == .loading else { return nil }
    phase = .finishing
    target = 1
    return .finish
  }

  mutating func faded() {
    guard phase == .finishing else { return }
    phase = .idle
    target = 0
  }
}
