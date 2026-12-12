import ArdiaDesign
import CoreGraphics
import Testing
@testable import ArdiaBrowsing
@testable import ArdiaWeb

@Suite struct BarGeometryTests {
  let geometry = BarGeometry(screen: CGSize(width: 402, height: 874))

  @Test func `the bar sits concentric with the display corner of a 402 by 874 iPhone`() {
    #expect(geometry.insets.edge == 38)
    #expect(geometry.gap == 12)
    #expect(geometry.row == CGRect(x: 38, y: 874 - 86, width: 402 - 76, height: 48))
    #expect(geometry.tabsButton == CGRect(x: 38, y: 788, width: 48, height: 48))
    #expect(geometry.plusButton == CGRect(x: 316, y: 788, width: 48, height: 48))
    #expect(geometry.address == CGRect(x: 98, y: 788, width: 206, height: 48))
    #expect(geometry.centerY == 812)
    #expect(geometry.sideSlide == 60)
  }

  @Test func `the pill is centred on the bar and clamped between its height and 240 points`() {
    #expect(geometry.pill(width: 120) == CGRect(x: 141, y: 797, width: 120, height: 30))
    #expect(geometry.pill(width: 10).width == BarGeometry.pillHeight)
    #expect(geometry.pill(width: 900).width == BarGeometry.pillMaxWidth)
    #expect(geometry.pill(width: 120, shift: 12).minX == 153)
  }

  @Test func `landscape safe areas push the row inward`() {
    let wide = BarGeometry(screen: CGSize(width: 874, height: 402), safeLeading: 62, safeTrailing: 62)
    #expect(wide.row.minX == 62 + wide.insets.edge)
    #expect(wide.row.maxX == 874 - 62 - wide.insets.edge)
  }

  @Test func `a square screen falls back to 16 point insets and never loses its controls`() {
    let square = BarGeometry(screen: CGSize(width: 120, height: 400))
    #expect(square.insets.edge == 16)
    #expect(square.address.width >= 0)
    #expect(square.row.width >= square.control * 3 + square.gap * 2)
  }
}

@Suite struct BarPresentationTests {
  @Test(arguments: [
    (BarFoldInput(scrollDirection: .down), BarPresentation.folded),
    (BarFoldInput(scrollDirection: .up), .expanded),
    (BarFoldInput(scrollDirection: .down, pillTapped: true), .expanded),
    (BarFoldInput(collapseEnabled: false, scrollDirection: .down), .expanded),
    (BarFoldInput(scrollDirection: .down, failed: true), .expanded),
    (BarFoldInput(scrollDirection: .down, findOpen: true), .hidden),
    (BarFoldInput(fullscreen: true), .hidden),
  ])
  func `scrolling folds the bar unless something needs it, and find or fullscreen hide it`(input: BarFoldInput, expected: BarPresentation) {
    #expect(input.presentation == expected)
  }
}

@Suite struct BarGestureTests {
  @Test(arguments: [
    (CGSize(width: 20, height: 3), true, true, BarGestureKind.pager),
    (CGSize(width: 4, height: -30), true, true, .deckPull),
    (CGSize(width: 2, height: 20), true, true, .none),
    (CGSize(width: 4, height: -30), false, true, .none),
    (CGSize(width: 20, height: 3), true, false, .none),
  ])
  func `a sideways drag pages, an upward drag pulls the deck, and anything else is left to the page`(
    translation: CGSize, pullEnabled: Bool, pagerEnabled: Bool, expected: BarGestureKind
  ) {
    #expect(BarGestureRules.intent(translation: translation, pullEnabled: pullEnabled, pagerEnabled: pagerEnabled) == expected)
  }

  @Test(arguments: [
    (CGFloat(-100), CGFloat(0), 3, 0),
    (-250, 0, 3, 1),
    (-60, -1200, 3, 1),
    (-100, -4000, 3, 2),
    (-100, -4000, 1, 1),
    (-2000, -4000, 9, 3),
    (-300, 2000, 3, 0),
    (-300, 4000, 3, 0),
    (120, 4000, 3, -2),
  ])
  func `a release lands where its momentum carries it, never back past where the drag began`(
    offset: CGFloat, velocity: CGFloat, after: Int, steps: Int
  ) {
    #expect(PagerPhysics.landing(offset: offset, velocity: velocity, stride: 414, before: 3, after: after) == steps)
  }

  @Test func `the pager rubber bands past the first and last tab`() {
    #expect(PagerPhysics.constrain(-200, stride: 414, before: 0, after: 1) == -200)
    let pastFirst = PagerPhysics.constrain(300, stride: 414, before: 0, after: 1)
    #expect(pastFirst > 0 && pastFirst < PagerPhysics.rubberReach)
    let pastLast = PagerPhysics.constrain(-900, stride: 414, before: 0, after: 1)
    #expect(pastLast < -414 && pastLast > -414 - PagerPhysics.rubberReach)
    #expect(PagerPhysics.landing(offset: pastFirst, velocity: 4000, stride: 414, before: 0, after: 1) == 0)
  }

  @Test func `a committed swipe selects the next tab and settles from where the finger let go`() {
    let pager = BarPager(now: { 0 })
    pager.configure(stride: 414, before: 1, after: 3)
    pager.begin()
    pager.drag(-250)
    #expect(pager.nearest == 1 && pager.isArmed)
    #expect(pager.end(velocity: 0) == 1)
    #expect(pager.value == 164)
    #expect(pager.before == 2 && pager.after == 2)
    #expect(pager.nearest == 0 && pager.isMoving)
  }

  @Test func `catching a settling swipe and flicking again keeps going tab by tab`() {
    let pager = BarPager(now: { 0 })
    pager.configure(stride: 414, before: 0, after: 4)
    var selected = 0
    for _ in 0..<3 {
      pager.hold()
      pager.begin()
      pager.drag(-300)
      selected += pager.end(velocity: -1200)
    }
    #expect(selected == 3)
    #expect(pager.before == 3 && pager.after == 1)
  }

  @Test func `a swipe that does not commit settles back on the same tab`() {
    let pager = BarPager(now: { 0 })
    pager.configure(stride: 414, before: 1, after: 1)
    pager.begin()
    pager.drag(-100)
    #expect(pager.end(velocity: 0) == 0)
    #expect(pager.value == -100)
    #expect(pager.before == 1 && pager.after == 1)
  }
}

@Suite struct BrowsingLaunchTests {
  @Test func `launch hooks work only in test builds`() {
    let arguments = ["app", "-ArdiaPageURL", "http://127.0.0.1:8000/", "-ArdiaFind", "lorem", "-ArdiaBrowseDelay", "1.5"]
    let test = BrowsingLaunch(isTestBuild: true, arguments: arguments)
    #expect(test.pageURL == "http://127.0.0.1:8000/")
    #expect(test.findQuery == "lorem")
    #expect(test.delay == .milliseconds(1500))
    #expect(BrowsingLaunch(isTestBuild: false, arguments: arguments) == BrowsingLaunch())
    #expect(BrowsingLaunch(isTestBuild: true, arguments: ["-ArdiaBrowseDelay", "1e9"]).delay == .seconds(3))
  }
}
