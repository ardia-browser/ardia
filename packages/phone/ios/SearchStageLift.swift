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
    var emitsReveal: Bool
  }

  enum StartAction: Equatable {
    case none
    case armFallback
    case arrive(Arrival)
  }

  private(set) var pendingKeyboard: PendingKeyboard?
  private(set) var hasRevealed = false

  mutating func reset() {
    pendingKeyboard = nil
    hasRevealed = false
  }

  mutating func keyboardMoved(up: Bool, travelling: Bool, isShown: Bool, isClosing: Bool, isStarted: Bool, now: Double, duration: Double, revealShare: Double, landsAt: Double, landingGrace: Double = 0) -> Arrival? {
    guard up else {
      pendingKeyboard = nil
      return nil
    }
    guard travelling, isShown, !isClosing else { return nil }
    guard isStarted else {
      pendingKeyboard = PendingKeyboard(startedAt: now, duration: duration)
      return nil
    }
    pendingKeyboard = nil
    let emitsReveal = !hasRevealed
    hasRevealed = true
    return Self.arrival(startedAt: now, now: now, duration: duration, revealShare: revealShare, landsAt: landsAt, landingGrace: landingGrace, emitsReveal: emitsReveal)
  }

  mutating func stageStarted(travelling: Bool, keyboardUp: Bool, now: Double, fallbackDuration: Double, revealShare: Double, landsAt: Double, landingGrace: Double = 0) -> StartAction {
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
    let emitsReveal = !hasRevealed
    hasRevealed = true
    return .arrive(Self.arrival(startedAt: pending?.startedAt ?? now, now: now, duration: pending?.duration ?? fallbackDuration, revealShare: revealShare, landsAt: landsAt, landingGrace: landingGrace, emitsReveal: emitsReveal))
  }

  mutating func fallbackArrived(duration: Double, revealShare: Double, landsAt: Double, landingGrace: Double = 0) -> Arrival {
    pendingKeyboard = nil
    let emitsReveal = !hasRevealed
    hasRevealed = true
    return Self.arrival(startedAt: 0, now: 0, duration: duration, revealShare: revealShare, landsAt: landsAt, landingGrace: landingGrace, emitsReveal: emitsReveal)
  }

  private static func arrival(startedAt: Double, now: Double, duration: Double, revealShare: Double, landsAt: Double, landingGrace: Double, emitsReveal: Bool) -> Arrival {
    let elapsed = max(0, now - startedAt)
    return Arrival(revealDelay: max(0, duration * revealShare - elapsed), revealDuration: duration * revealShare, landAfter: max(0, duration * landsAt + landingGrace - elapsed), emitsReveal: emitsReveal)
  }
}

enum StageBackdropUpdate: Equatable {
  case none
  case clear
  case show
  case attach
}

func stageBackdropUpdate(hasBackdropId: Bool, isShown: Bool, isClosing: Bool, backdropShown: Bool) -> StageBackdropUpdate {
  guard hasBackdropId else { return .clear }
  if isShown, !isClosing { return .show }
  if isShown, backdropShown { return .attach }
  return .none
}

enum StageMorphSurfaceKind: Equatable {
  case systemGlass
  case clarityGlass
  case frosted
  case classic
}

func stageMorphSurface(usesGlass: Bool, frosted: Bool, clarity: Double, standardClarity: Double = 0.5) -> StageMorphSurfaceKind {
  if usesGlass {
    return abs(clarity - standardClarity) > 0.001 ? .clarityGlass : .systemGlass
  }
  return frosted ? .frosted : .classic
}

struct StageTravelReveal: Equatable {
  private(set) var wordsCaptured = false
  private(set) var editedDuringTravel = false

  init(wordsCaptured: Bool = false) {
    self.wordsCaptured = wordsCaptured
  }

  var shouldHoldFieldReveal: Bool { !editedDuringTravel }
  var revealsFieldWithRows: Bool { !wordsCaptured && !editedDuringTravel }
  var handsOffWordsOnLanding: Bool { wordsCaptured && !editedDuringTravel }

  mutating func acceptEdit() -> Bool {
    guard handsOffWordsOnLanding else { return false }
    editedDuringTravel = true
    return true
  }
}
