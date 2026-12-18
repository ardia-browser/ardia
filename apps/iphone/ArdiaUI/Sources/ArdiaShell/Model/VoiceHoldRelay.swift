import CoreGraphics

nonisolated public enum VoiceHoldEvent: Hashable, Sendable {
  case moved(distance: CGFloat)
  case lifted
  case interrupted
}

public final class VoiceHoldRelay {
  private var backlog: [VoiceHoldEvent] = []
  private var listener: ((VoiceHoldEvent) -> Void)?
  private var origin: CGPoint?
  private var held = false
  public private(set) var isHolding = false

  public init() {}

  public func touchDown() {
    held = false
  }

  public func begin(at point: CGPoint) {
    held = true
    isHolding = true
    origin = point
    backlog = []
  }

  public func move(to point: CGPoint) {
    guard let origin else { return }
    send(.moved(distance: hypot(point.x - origin.x, point.y - origin.y)))
  }

  public func send(_ event: VoiceHoldEvent) {
    guard isHolding else { return }
    if case .moved = event {} else {
      isHolding = false
      origin = nil
    }
    if let listener {
      listener(event)
    } else {
      backlog.append(event)
    }
  }

  public func takeTap() -> Bool {
    defer { held = false }
    return !held
  }

  public func attach(_ listener: @escaping (VoiceHoldEvent) -> Void) {
    self.listener = listener
    let pending = backlog
    backlog = []
    pending.forEach(listener)
  }

  public func detach() {
    listener = nil
    backlog = []
    isHolding = false
    origin = nil
  }
}
