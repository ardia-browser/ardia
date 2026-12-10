import CoreGraphics
import Testing
@testable import PhoneMotion

private func state(keyboard: CGFloat = 0, anticipated: CGFloat? = nil, landed: Bool, shown: Bool = true, closing: Bool = false, reduceMotion: Bool) -> StageLiftState {
  StageLiftState(keyboardHeight: keyboard, safeBottom: 34, anticipated: anticipated, hasLanded: landed, isShown: shown, isClosing: closing, reduceMotion: reduceMotion)
}

@Test func reduceMotionOpensAtItsRestingLiftSoLandingOnlyFades() {
  let before = state(landed: false, reduceMotion: true).lift
  let after = state(landed: true, reduceMotion: true).lift
  #expect(before == 34)
  #expect(after == 34)
}

@Test func reduceMotionClosesInPlaceWithoutDroppingToTheBottomEdge() {
  #expect(state(landed: true, closing: true, reduceMotion: true).lift == 34)
}

@Test func withMotionTheStageRisesFromTheBottomEdgeToItsRestingLift() {
  #expect(state(landed: false, reduceMotion: false).lift == 0)
  #expect(state(landed: true, reduceMotion: false).lift == 34)
  #expect(state(landed: true, closing: true, reduceMotion: false).lift == 0)
}

@Test func aShownKeyboardAlwaysOwnsTheLift() {
  for reduceMotion in [false, true] {
    #expect(state(keyboard: 300, landed: false, reduceMotion: reduceMotion).lift == 300)
    #expect(state(keyboard: 300, landed: true, closing: true, reduceMotion: reduceMotion).lift == 300)
  }
}

@Test func anAnticipatedKeyboardLiftsTheStageBeforeItLands() {
  #expect(state(anticipated: 320, landed: false, reduceMotion: false).lift == 320)
  #expect(state(anticipated: 320, landed: false, closing: true, reduceMotion: false).lift == 0)
}

@Test func reduceMotionHoldsTheLiftWhenSearchClosesWithTheKeyboardUpSoTheKeyboardLeavingCannotSlideIt() {
  let closingOverKeyboard = state(keyboard: 300, landed: true, reduceMotion: true)
  #expect(closingOverKeyboard.holdsLiftOnClose)
  #expect(closingOverKeyboard.lift == 300)
  #expect(!state(keyboard: 300, landed: true, reduceMotion: false).holdsLiftOnClose)
}

@Test func anAnticipatedLiftIsHeldOnCloseWithOrWithoutReduceMotion() {
  #expect(state(anticipated: 320, landed: false, reduceMotion: false).holdsLiftOnClose)
  #expect(state(anticipated: 320, landed: false, reduceMotion: true).holdsLiftOnClose)
}

@Test func reduceMotionKeepsAnExpiredKeyboardAnticipationInPlaceInsteadOfSpringingDown() {
  let anticipating = state(anticipated: 320, landed: false, reduceMotion: true)
  #expect(!anticipating.settlesAnticipation)
  #expect(anticipating.keepsAnticipation(whenKeyboardMovesTo: 0))
  #expect(!anticipating.keepsAnticipation(whenKeyboardMovesTo: 300))
  #expect(anticipating.lift == 320)
}

@Test func withMotionAnExpiredKeyboardAnticipationSettlesToTheSafeArea() {
  let anticipating = state(anticipated: 320, landed: false, reduceMotion: false)
  #expect(anticipating.settlesAnticipation)
  #expect(!anticipating.keepsAnticipation(whenKeyboardMovesTo: 0))
}

@Test func reduceMotionKeepsHeldLiftThroughKeyboardFramesWhileClosing() {
  #expect(!state(keyboard: 300, landed: true, closing: true, reduceMotion: true).releasesHeldLiftOnKeyboardMatch)
  #expect(state(keyboard: 300, landed: true, closing: false, reduceMotion: true).releasesHeldLiftOnKeyboardMatch)
  #expect(state(keyboard: 300, landed: true, closing: true, reduceMotion: false).releasesHeldLiftOnKeyboardMatch)
}

@Test func keyboardRisingBeforeStartDefersRevealUntilStartAndKeepsLandingWatch() {
  var startup = StageTravelStartup()
  let early = startup.keyboardMoved(up: true, travelling: true, isShown: true, isClosing: false, isStarted: false, now: 10.0, duration: 0.4, revealShare: 0.5, landsAt: 0.85)
  #expect(early == nil)
  let action = startup.stageStarted(travelling: true, keyboardUp: true, now: 10.05, fallbackDuration: 0.3, revealShare: 0.5, landsAt: 0.85)
  guard case .arrive(let arrival) = action else {
    Issue.record("Expected start to schedule arrival after early keyboard, got \(action)")
    return
  }
  #expect(abs(arrival.revealDelay - 0.15) < 0.0001)
  #expect(abs(arrival.revealDuration - 0.2) < 0.0001)
  #expect(abs(arrival.landAfter - 0.29) < 0.0001)
}

@Test func normalOrderArmsFallbackThenArrivesWhenKeyboardRises() {
  var startup = StageTravelStartup()
  let started = startup.stageStarted(travelling: true, keyboardUp: false, now: 10.0, fallbackDuration: 0.3, revealShare: 0.5, landsAt: 0.85)
  #expect(started == .armFallback)
  let arrival = startup.keyboardMoved(up: true, travelling: true, isShown: true, isClosing: false, isStarted: true, now: 10.02, duration: 0.4, revealShare: 0.5, landsAt: 0.85)
  #expect(arrival == StageTravelStartup.Arrival(revealDelay: 0.2, revealDuration: 0.2, landAfter: 0.34))
}

@Test func earlyKeyboardThatDropsBeforeStartFallsBackCleanly() {
  var startup = StageTravelStartup()
  let rose = startup.keyboardMoved(up: true, travelling: true, isShown: true, isClosing: false, isStarted: false, now: 10.0, duration: 0.4, revealShare: 0.5, landsAt: 0.85)
  let dropped = startup.keyboardMoved(up: false, travelling: true, isShown: true, isClosing: false, isStarted: false, now: 10.03, duration: 0.25, revealShare: 0.5, landsAt: 0.85)
  let started = startup.stageStarted(travelling: true, keyboardUp: false, now: 10.05, fallbackDuration: 0.3, revealShare: 0.5, landsAt: 0.85)
  #expect(rose == nil)
  #expect(dropped == nil)
  #expect(started == .armFallback)
}

@Test func keyboardAlreadyUpAtStartWithoutPriorMoveStillCompletesTravelAndClampsElapsed() {
  var immediate = StageTravelStartup()
  let direct = immediate.stageStarted(travelling: true, keyboardUp: true, now: 20.0, fallbackDuration: 0.3, revealShare: 0.5, landsAt: 0.85)
  guard case .arrive(let directArrival) = direct else {
    Issue.record("Expected arrival when keyboard is already up, got \(direct)")
    return
  }
  #expect(abs(directArrival.revealDelay - 0.15) < 0.0001)
  #expect(abs(directArrival.landAfter - 0.255) < 0.0001)

  var delayed = StageTravelStartup()
  let early = delayed.keyboardMoved(up: true, travelling: true, isShown: true, isClosing: false, isStarted: false, now: 20.0, duration: 0.4, revealShare: 0.5, landsAt: 0.85)
  #expect(early == nil)
  let late = delayed.stageStarted(travelling: true, keyboardUp: true, now: 21.0, fallbackDuration: 0.3, revealShare: 0.5, landsAt: 0.85)
  guard case .arrive(let lateArrival) = late else {
    Issue.record("Expected clamped arrival after long delay, got \(late)")
    return
  }
  #expect(lateArrival.revealDelay == 0)
  #expect(lateArrival.landAfter == 0)
}
