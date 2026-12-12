import ArdiaDesign
import CoreGraphics
import Testing
@testable import ArdiaBrowsing
@testable import ArdiaWeb

@Suite struct BarGeometryTests {
  let geometry = BarGeometry(screen: CGSize(width: 402, height: 874))

  @Test func `the bar sits at a 20 point margin on a 402 by 874 iPhone`() {
    #expect(geometry.insets.edge == 20)
    #expect(geometry.gap == 12)
    #expect(geometry.row == CGRect(x: 20, y: 874 - 68, width: 402 - 40, height: 48))
    #expect(geometry.tabsButton == CGRect(x: 20, y: 806, width: 48, height: 48))
    #expect(geometry.plusButton == CGRect(x: 334, y: 806, width: 48, height: 48))
    #expect(geometry.address == CGRect(x: 80, y: 806, width: 242, height: 48))
    #expect(geometry.centerY == 830)
    #expect(geometry.sideSlide == 60)
  }

  @Test func `accessibility text grows the bar by part of the text growth and stops at the chrome cap`() {
    #expect(BarGeometry.control(fontScale: 1) == 48)
    #expect(BarGeometry.control(fontScale: 0.8) == 48)
    let largest = BarGeometry(screen: CGSize(width: 402, height: 874), fontScale: 3.1)
    #expect(largest.control == 58)
    #expect(abs(largest.row.maxY - (874 - 20)) < 0.001)
    #expect(largest.toastAnchorBottom == 78)
  }

  @Test func `the pill is centred on the bar and clamped between its height and 240 points`() {
    #expect(geometry.pill(width: 120) == CGRect(x: 141, y: 815, width: 120, height: 30))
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
  @Test func `a sideways drag pages, an upward drag pulls the deck, and a downward one fails`() {
    #expect(BarGestureRules.classify(translation: CGSize(width: 20, height: 3), pullEnabled: true, pagerEnabled: true) == .pager)
    #expect(BarGestureRules.classify(translation: CGSize(width: 4, height: -30), pullEnabled: true, pagerEnabled: true) == .deckPull)
    #expect(BarGestureRules.classify(translation: CGSize(width: 2, height: 20), pullEnabled: true, pagerEnabled: true) == .none)
    #expect(BarGestureRules.classify(translation: CGSize(width: 6, height: -6), pullEnabled: true, pagerEnabled: true) == .undecided)
    #expect(BarGestureRules.classify(translation: CGSize(width: 4, height: -30), pullEnabled: false, pagerEnabled: true) == .none)
  }

  @Test func `the pager rubber bands at the ends and commits past half or on a flick`() {
    #expect(abs(PagerPhysics.rubberBand(10000)) < PagerPhysics.rubberReach)
    #expect(PagerPhysics.rubberBand(-30) < 0)
    #expect(PagerPhysics.commits(offset: -200, velocity: 0, span: 326))
    #expect(!PagerPhysics.commits(offset: -100, velocity: 0, span: 326))
    #expect(PagerPhysics.commits(offset: -60, velocity: -1200, span: 326))
    #expect(!PagerPhysics.commits(offset: -200, velocity: 600, span: 326))
    #expect(!PagerPhysics.commits(offset: 0, velocity: 4000, span: 326))
    #expect(PagerPhysics.progress(offset: -500, span: 402) == 1)
  }

  @Test func `the deck pull lands after 90 points or a quick flick and a downward fling vetoes it`() {
    #expect(DeckPullRules.lands(travel: 90, upwardVelocity: 0))
    #expect(!DeckPullRules.lands(travel: 60, upwardVelocity: 100))
    #expect(DeckPullRules.lands(travel: 20, upwardVelocity: 1000))
    #expect(!DeckPullRules.lands(travel: 200, upwardVelocity: -300))
    #expect(DeckPullRules.progress(travel: 130) == 0.5)
    #expect(DeckPullRules.progress(travel: 520) == 1.35)
    #expect(DeckPullRules.glyphOpacity(rise: 0) == 1)
    #expect(DeckPullRules.glyphOpacity(rise: 44) == 0)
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
