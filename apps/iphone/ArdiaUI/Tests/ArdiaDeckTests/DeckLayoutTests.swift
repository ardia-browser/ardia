import ArdiaDesign
import CoreGraphics
import Testing
@testable import ArdiaDeck

struct DeckLayoutTests {
  @Test func `the grid fits two 165 point columns on a 402 point phone`() {
    let grid = DeckGridLayout(geometry: DeckGeometry(screen: CGSize(width: 402, height: 874), safeTop: 62))
    #expect(grid.columns == 2)
    #expect(grid.columnWidth == 165)
    #expect(grid.corner == 38)
    #expect(grid.closeCenterInset == 38)
    #expect(grid.top == 118)
    #expect(abs(grid.bottom - 110) < 0.001)
  }

  @Test func `square phones fall back to an 18 point close inset`() {
    let grid = DeckGridLayout(geometry: DeckGeometry(screen: CGSize(width: 375, height: 667), safeTop: 20))
    #expect(grid.corner == 0)
    #expect(grid.closeCenterInset == 18)
  }

  @Test(arguments: [
    (CGFloat(10), CGFloat(600), true),
    (100, -300, false),
    (90, 0, true),
    (-90, 0, true),
    (40, 0, false),
  ])
  func `grid swipe closes on velocity or past half the tile`(dx: CGFloat, velocity: CGFloat, closes: Bool) {
    #expect(DeckGridLayout.swipeCloses(dx: dx, velocity: velocity, width: 165) == closes)
  }

  @Test(arguments: [CGFloat(120), -120, 30, -5])
  func `a released tile departs from under the finger to the fly distance`(dx: CGFloat) {
    let departure = DeckGridLayout.swipeDepartureOffset(dx: dx, width: 165)
    #expect(dx + departure == DeckGridLayout.swipeFlyDistance(dx: dx, width: 165))
    #expect(departure.sign == dx.sign)
    #expect(abs(dx + departure) >= 2 * 165)
  }

  @Test func `the pull lands past 90 points or on an upward flick`() {
    #expect(DeckPull.lands(travel: 90, velocityY: 0))
    #expect(!DeckPull.lands(travel: 89, velocityY: 0))
    #expect(DeckPull.lands(travel: 16, velocityY: -900))
    #expect(!DeckPull.lands(travel: 15, velocityY: -900))
    #expect(!DeckPull.lands(travel: 300, velocityY: 250))
  }

  @Test func `the pull rubber bands past the card`() {
    #expect(DeckPull.shrink(travel: 150, pull: 300) == 0.5)
    let past = DeckPull.shrink(travel: 900, pull: 300)
    #expect(past > 1 && past < 1.35)
    #expect(DeckPull.speed(velocityY: -1_000_000, pull: 300) == 14)
  }

  @Test func `space paging commits one page at half the width`() {
    #expect(SpacePaging.target(dx: -210, velocity: 0, index: 0, count: 3, width: 402) == 1)
    #expect(SpacePaging.target(dx: -100, velocity: -600, index: 0, count: 3, width: 402) == 1)
    #expect(SpacePaging.target(dx: -100, velocity: 0, index: 0, count: 3, width: 402) == 0)
    #expect(SpacePaging.target(dx: -900, velocity: -9000, index: 2, count: 3, width: 402) == 2)
    #expect(SpacePaging.target(dx: 300, velocity: 0, index: 1, count: 3, width: 402) == 0)
  }

  @Test func `space paging rubber bands at the ends`() {
    let end = SpacePaging.offset(dx: 400, index: 0, count: 2, width: 402)
    #expect(end > 0 && end < 402 * 0.18)
    #expect(SpacePaging.offset(dx: -500, index: 0, count: 2, width: 402) == -402)
  }

  @Test func `deck order keeps shown order and slots new tabs before their next neighbour`() {
    #expect(DeckOrder.merge(shown: ["b", "a"], live: ["a", "b", "c"]) == ["b", "a", "c"])
    #expect(DeckOrder.merge(shown: ["a", "c"], live: ["a", "b", "c"]) == ["a", "b", "c"])
    #expect(DeckOrder.merge(shown: ["x", "a"], live: ["a"]) == ["a"])
    #expect(DeckOrder.moving("c", before: "a", in: ["a", "b", "c"]) == ["c", "a", "b"])
    #expect(DeckOrder.moving("a", before: nil, in: ["a", "b", "c"]) == ["b", "c", "a"])
  }

  @Test func `a critically damped spring settles on its target`() {
    let spring = SpringValue(from: 0, target: 10, velocity: 0, token: .init(response: 0.26, damping: 1))
    #expect(spring.value(at: 0) == 0)
    #expect(abs(spring.value(at: 2) - 10) < 0.001)
    #expect(spring.isSettled(at: 2))
    let carried = SpringValue(from: 0, target: 10, velocity: 50, token: .init(response: 0.26, damping: 1))
    #expect(carried.velocity(at: 0) == 50)
    #expect(carried.value(at: 0.05) > spring.value(at: 0.05))
  }

  @Test func `an underdamped spring overshoots a little and settles`() {
    let spring = SpringValue(from: 0, target: 1, velocity: 0, token: .init(response: 0.28, damping: 0.92))
    let peak = stride(from: 0.0, through: 1.0, by: 0.005).map(spring.value(at:)).max() ?? 0
    #expect(peak > 1 && peak < 1.01)
    #expect(abs(spring.value(at: 3) - 1) < 0.0001)
  }

  @Test func `the animator interrupts at the presented value and keeps its velocity`() {
    var clock = 0.0
    let animator = DeckAnimator(0, now: { clock })
    animator.animate(to: 10, token: .init(response: 0.26, damping: 1))
    clock = 0.1
    let mid = animator.presented
    #expect(mid > 0 && mid < 10)
    #expect(animator.velocity > 0)
    #expect(animator.stop() == mid)
    #expect(!animator.isAnimating)
    animator.animate(to: 0, velocity: -5, token: .init(response: 0.26, damping: 1))
    clock = 5
    animator.tick()
    #expect(animator.value == 0)
    #expect(!animator.isAnimating)
  }
}
