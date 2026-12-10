import CoreGraphics

struct StageLiftState: Equatable {
  var keyboardHeight: CGFloat
  var safeBottom: CGFloat
  var anticipated: CGFloat?
  var hasLanded: Bool
  var isShown: Bool
  var isClosing: Bool
  var reduceMotion: Bool

  var lift: CGFloat {
    guard keyboardHeight <= 0 else { return keyboardHeight }
    let rests = reduceMotion ? isShown : !isClosing && (hasLanded || (isShown && anticipated != nil))
    return rests ? max(anticipated ?? keyboardHeight, safeBottom) : keyboardHeight
  }

  var holdsLiftOnClose: Bool {
    reduceMotion || (anticipated != nil && keyboardHeight <= 0)
  }

  var settlesAnticipation: Bool {
    anticipated != nil && !reduceMotion
  }

  func keepsAnticipation(whenKeyboardMovesTo height: CGFloat) -> Bool {
    reduceMotion && anticipated != nil && height <= 0
  }

  var releasesHeldLiftOnKeyboardMatch: Bool {
    !(isClosing && reduceMotion)
  }
}

struct StageTravelStartup: Equatable {
  struct PendingKeyboard: Equatable {
    var startedAt: Double
    var duration: Double
  }

  struct Arrival: Equatable {
    var revealDelay: Double
    var revealDuration: Double
    var landAfter: Double
  }

  enum StartAction: Equatable {
    case none
    case armFallback
    case arrive(Arrival)
  }

  private(set) var pendingKeyboard: PendingKeyboard?

  mutating func reset() {
    pendingKeyboard = nil
  }

  mutating func keyboardMoved(up: Bool, travelling: Bool, isShown: Bool, isClosing: Bool, isStarted: Bool, now: Double, duration: Double, revealShare: Double, landsAt: Double) -> Arrival? {
    guard up else {
      pendingKeyboard = nil
      return nil
    }
    guard travelling, isShown, !isClosing else { return nil }
    guard isStarted else {
      let startedAt = pendingKeyboard?.startedAt ?? now
      pendingKeyboard = PendingKeyboard(startedAt: startedAt, duration: duration)
      return nil
    }
    pendingKeyboard = nil
    return Self.arrival(startedAt: now, now: now, duration: duration, revealShare: revealShare, landsAt: landsAt)
  }

  mutating func stageStarted(travelling: Bool, keyboardUp: Bool, now: Double, fallbackDuration: Double, revealShare: Double, landsAt: Double) -> StartAction {
    guard travelling else {
      pendingKeyboard = nil
      return .none
    }
    guard keyboardUp else {
      pendingKeyboard = nil
      return .armFallback
    }
    let pending = pendingKeyboard
    pendingKeyboard = nil
    return .arrive(Self.arrival(startedAt: pending?.startedAt ?? now, now: now, duration: pending?.duration ?? fallbackDuration, revealShare: revealShare, landsAt: landsAt))
  }

  private static func arrival(startedAt: Double, now: Double, duration: Double, revealShare: Double, landsAt: Double) -> Arrival {
    let elapsed = max(0, now - startedAt)
    return Arrival(revealDelay: max(0, duration * revealShare - elapsed), revealDuration: duration * revealShare, landAfter: max(0, duration * landsAt - elapsed))
  }
}
