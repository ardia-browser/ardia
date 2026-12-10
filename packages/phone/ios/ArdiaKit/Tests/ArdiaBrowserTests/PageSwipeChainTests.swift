import CoreGraphics
import Testing
@testable import ArdiaBrowser

@Suite struct PageSwipeChainTests {
  @Test func verticalAndDiagonalGesturesNeverBeginASwipe() {
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 0, y: 40), velocity: CGPoint(x: 0, y: 800)) == nil)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 15, y: 12), velocity: CGPoint(x: 500, y: 400)) == nil)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 3, y: 20), velocity: CGPoint(x: 100, y: 900)) == nil)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: CGFloat.nan, y: 0), velocity: CGPoint(x: 500, y: 0)) == nil)
    #expect(PageSwipeChain<String>.direction(translation: .zero, velocity: CGPoint(x: CGFloat.infinity, y: 0)) == nil)
  }

  @Test func directionUsesTranslationPastDecideDistanceAndVelocityBeforeIt() {
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 12, y: 2), velocity: CGPoint(x: -50, y: 0)) == .back)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: -12, y: 2), velocity: .zero) == .forward)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 4, y: 0), velocity: CGPoint(x: 300, y: 20)) == .back)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: -4, y: 0), velocity: CGPoint(x: -300, y: 20)) == .forward)
    #expect(PageSwipeChain<String>.direction(translation: CGPoint(x: 4, y: 0), velocity: .zero) == nil)
  }

  @Test func ordinarySwipePreservesDirectionalNavigationAndRespectsWebKitAvailability() {
    let chain = PageSwipeChain<String>()
    let items = ["A", "B", "C"]

    let directionalBack = chain.availability(
      for: .back, items: items, currentIndex: 2,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(directionalBack == .directionalHistory)

    let filteredBackBlocked = chain.availability(
      for: .back, items: items, currentIndex: 2,
      fallbackCanGoBack: false, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(filteredBackBlocked == .blocked)

    let filteredBackPastHistory = chain.availability(
      for: .back, items: items, currentIndex: 2,
      fallbackCanGoBack: false, fallbackCanGoForward: false,
      closesPastBack: true, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(filteredBackPastHistory == .pastHistory)
  }

  @Test func chainedBackSwipesStepPastStaleBackForwardList() {
    var chain = PageSwipeChain<String>()
    let items = ["A", "B", "C", "D"]

    let first = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(first == .directionalHistory)

    chain.settling = .init(direction: .back, isPastHistory: false, target: nil)

    let projectedSecond = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(projectedSecond == .history(index: 1, item: "B"))

    chain.settling = nil
    chain.recordNavigation(to: "C", from: "D", committedDocuments: 1, sameDocumentNavigations: 0)

    let second = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(second == .history(index: 1, item: "B"))

    chain.settling = .init(direction: .back, isPastHistory: false, target: "B")
    let projectedThird = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(projectedThird == .history(index: 0, item: "A"))

    chain.settling = nil
    chain.recordNavigation(to: "B", from: "D", committedDocuments: 1, sameDocumentNavigations: 0)
    let third = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(third == .history(index: 0, item: "A"))

    chain.recordNavigation(to: "A", from: "D", committedDocuments: 1, sameDocumentNavigations: 0)
    let fourthBlocked = chain.availability(
      for: .back, items: items, currentIndex: 3,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(fourthBlocked == .blocked)
  }

  @Test func chainedBackAtStartOfHistoryRespectsClosesPastBack() {
    var chain = PageSwipeChain<String>()
    let items = ["A", "B"]
    chain.settling = .init(direction: .back, isPastHistory: false, target: "A")

    let blocked = chain.availability(
      for: .back, items: items, currentIndex: 1,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(blocked == .blocked)

    let past = chain.availability(
      for: .back, items: items, currentIndex: 1,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: true, reopensPastForward: false,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(past == .pastHistory)
  }

  @Test func chainingForwardImmediatelyAfterBackTargetsOriginAndClearsPending() {
    var chain = PageSwipeChain<String>()
    let items = ["A", "B", "C"]
    chain.settling = .init(direction: .back, isPastHistory: false, target: "B")

    let projectedForward = chain.availability(
      for: .forward, items: items, currentIndex: 2,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 2, sameDocumentNavigations: 0
    )
    #expect(projectedForward == .history(index: 2, item: "C"))

    chain.settling = nil
    chain.recordNavigation(to: "B", from: "C", committedDocuments: 2, sameDocumentNavigations: 0)
    let forward = chain.availability(
      for: .forward, items: items, currentIndex: 2,
      fallbackCanGoBack: true, fallbackCanGoForward: false,
      closesPastBack: false, reopensPastForward: false,
      committedDocuments: 2, sameDocumentNavigations: 0
    )
    #expect(forward == .history(index: 2, item: "C"))

    chain.recordNavigation(to: "C", from: "C", committedDocuments: 2, sameDocumentNavigations: 0)
    #expect(chain.pending == nil)
  }

  @Test func settlingPastHistoryBlocksAdditionalChainedSwipes() {
    var chain = PageSwipeChain<String>()
    chain.settling = .init(direction: .back, isPastHistory: true, target: nil)
    let result = chain.availability(
      for: .back, items: ["A"], currentIndex: 0,
      fallbackCanGoBack: false, fallbackCanGoForward: false,
      closesPastBack: true, reopensPastForward: true,
      committedDocuments: 1, sameDocumentNavigations: 0
    )
    #expect(result == .blocked)
  }

  @Test func pendingNavigationExpiresAfterCommitSameDocOrCurrentItemMove() {
    var chain = PageSwipeChain<String>()
    let items = ["A", "B", "C"]
    chain.recordNavigation(to: "B", from: "C", committedDocuments: 4, sameDocumentNavigations: 1)

    #expect(chain.logicalIndex(in: items, currentIndex: 2, committedDocuments: 4, sameDocumentNavigations: 1) == 1)
    #expect(chain.logicalIndex(in: items, currentIndex: 2, committedDocuments: 5, sameDocumentNavigations: 1) == 2)
    #expect(chain.logicalIndex(in: items, currentIndex: 2, committedDocuments: 4, sameDocumentNavigations: 2) == 2)
    #expect(chain.logicalIndex(in: items, currentIndex: 1, committedDocuments: 4, sameDocumentNavigations: 1) == 1)
    #expect(chain.logicalIndex(in: ["A", "C"], currentIndex: 1, committedDocuments: 4, sameDocumentNavigations: 1) == 1)
  }

  @Test func unrestoredEmptyHistoryFallsBackWhenIdleAndBlocksWhileSettling() {
    var chain = PageSwipeChain<String>()
    #expect(
      chain.availability(
        for: .back, items: [], currentIndex: -1,
        fallbackCanGoBack: true, fallbackCanGoForward: false,
        closesPastBack: false, reopensPastForward: false,
        committedDocuments: 0, sameDocumentNavigations: 0
      ) == .directionalHistory
    )
    chain.settling = .init(direction: .back, isPastHistory: false, target: nil)
    #expect(
      chain.availability(
        for: .back, items: [], currentIndex: -1,
        fallbackCanGoBack: true, fallbackCanGoForward: false,
        closesPastBack: true, reopensPastForward: false,
        committedDocuments: 0, sameDocumentNavigations: 0
      ) == .blocked
    )
  }

  @Test func commitAndSettleVelocityScaleByRemainingDistanceAndCap() {
    #expect(PageSwipeChain<String>.shouldCommit(translation: 90, velocity: 0, direction: .back, ended: true, commitDistance: 80, flickDistance: 24))
    #expect(!PageSwipeChain<String>.shouldCommit(translation: 90, velocity: -60, direction: .back, ended: true, commitDistance: 80, flickDistance: 24))
    #expect(PageSwipeChain<String>.shouldCommit(translation: 30, velocity: 700, direction: .back, ended: true, commitDistance: 80, flickDistance: 24))
    #expect(!PageSwipeChain<String>.shouldCommit(translation: 90, velocity: 700, direction: .back, ended: false, commitDistance: 80, flickDistance: 24))
    #expect(PageSwipeChain<String>.shouldCommit(translation: -90, velocity: 0, direction: .forward, ended: true, commitDistance: 80, flickDistance: 24))

    let nearFinish = PageSwipeChain<String>.settleInitialVelocity(velocity: 400, progress: 0.75, width: 400, commit: true, maxVelocity: 6)
    #expect(nearFinish == 4)
    let capped = PageSwipeChain<String>.settleInitialVelocity(velocity: 2000, progress: 0.9, width: 400, commit: true, maxVelocity: 6)
    #expect(capped == 6)
    let snapBack = PageSwipeChain<String>.settleInitialVelocity(velocity: 200, progress: 0.25, width: 400, commit: false, maxVelocity: 6)
    #expect(snapBack == 2)
  }

  @Test func paintGraceStaysWithinHoldDeadline() {
    #expect(PageSwipeChain<String>.paintGrace(remaining: .milliseconds(400), firstPaintGrace: .milliseconds(50)) == .milliseconds(50))
    #expect(PageSwipeChain<String>.paintGrace(remaining: .milliseconds(20), firstPaintGrace: .milliseconds(50)) == .milliseconds(20))
    #expect(PageSwipeChain<String>.paintGrace(remaining: .zero, firstPaintGrace: .milliseconds(50)) == .zero)
    #expect(PageSwipeChain<String>.paintGrace(remaining: .milliseconds(-10), firstPaintGrace: .milliseconds(50)) == .zero)
  }
}
