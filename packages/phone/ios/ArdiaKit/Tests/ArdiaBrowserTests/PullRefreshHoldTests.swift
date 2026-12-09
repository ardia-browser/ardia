import Testing
@testable import ArdiaBrowser

@Suite struct PullRefreshHoldTests {
  @Test func `the spinner holds until the reload commits`() {
    var hold = PullRefreshHold()
    hold.pulled(generation: 4)
    let beforeStart = hold.ends(loading: false, committed: true, generation: 4)
    let provisional = hold.ends(loading: true, committed: false, generation: 5)
    let committed = hold.ends(loading: true, committed: true, generation: 5)
    #expect(!beforeStart, "the old document's state must not end the pull")
    #expect(!provisional)
    #expect(committed)
    #expect(!hold.isHolding)
  }

  @Test func `a reload that stops without committing ends the pull`() {
    var hold = PullRefreshHold()
    hold.pulled(generation: 2)
    let stopped = hold.ends(loading: false, committed: true, generation: 3)
    #expect(stopped)
  }

  @Test func `load changes without a pull end nothing`() {
    var hold = PullRefreshHold()
    let ended = hold.ends(loading: false, committed: true, generation: 9)
    #expect(!ended)
  }

  @Test func `the start grace only ends a pull whose reload never began`() {
    var started = PullRefreshHold()
    started.pulled(generation: 1)
    let startedEnds = started.endsUnstarted(generation: 2)
    var stalled = PullRefreshHold()
    stalled.pulled(generation: 1)
    let stalledEnds = stalled.endsUnstarted(generation: 1)
    #expect(!startedEnds)
    #expect(started.isHolding)
    #expect(stalledEnds)
    #expect(!stalled.isHolding)
  }
}
