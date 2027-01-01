import CoreGraphics
import Testing
@testable import ArdiaWeb

@Suite struct VideoGestureTests {
  private let size = CGSize(width: 400, height: 800)

  private func begins(_ x: CGFloat, _ y: CGFloat, _ across: CGFloat, _ down: CGFloat) -> VideoGesture? {
    VideoGesture.begins(at: CGPoint(x: x, y: y), velocity: CGPoint(x: across, y: down), in: size)
  }

  @Test func `the side and direction of a swipe pick what it changes`() {
    #expect(begins(80, 400, 10, -300) == .brightness)
    #expect(begins(320, 400, 10, 300) == .volume)
    #expect(begins(80, 400, 300, 10) == .seek)
    #expect(begins(200, 400, -300, 10) == .seek)
  }

  @Test func `edges, the middle and diagonals stay with the system`() {
    for (x, y) in [(20, 400), (380, 400), (200, 20), (200, 780)] as [(CGFloat, CGFloat)] { #expect(begins(x, y, 300, 0) == nil) }
    #expect(begins(200, 400, 0, 300) == nil)
    #expect(begins(80, 400, 300, 300) == nil)
  }

  @Test func `levels follow the finger and stop at both ends`() {
    #expect(abs(VideoGesture.level(from: 0.5, travelled: -160, height: 800) - 0.75) < 0.001)
    #expect(VideoGesture.level(from: 0.5, travelled: 800, height: 800) == 0)
    #expect(VideoGesture.level(from: 0.5, travelled: -800, height: 800) == 1)
    #expect(VideoGesture.level(from: 0.5, travelled: 100, height: 0) == 0.5)
  }

  @Test func `a full-width swipe seeks at most three minutes and stays inside the video`() throws {
    let film = try #require(VideoClock([600, 7200, 1]))
    #expect(film.target(travelled: 400, width: 400) == 780)
    #expect(film.target(travelled: -200, width: 400) == 510)
    let clip = try #require(VideoClock([5, 10, 1]))
    #expect(clip.target(travelled: 400, width: 400) == 10)
    #expect(clip.target(travelled: -400, width: 400) == 0)
    #expect(clip.target(travelled: 100, width: 0) == 5)
  }

  @Test func `a page cannot hand over a clock that makes no sense`() {
    let refused: [Any?] = [nil, "1,2,3", [1, 2], [1, 2, 3, 4], ["1", 2, 1], [true, 2, 1], [1, 0, 1], [1, -2, 1], [1, Double.infinity, 1], [Double.nan, 2, 1], [1, 1e12, 1], [1, 2, "1"]]
    for value in refused { #expect(VideoClock(value) == nil) }
    #expect(VideoClock([-4, 10, 1])?.position == 0)
    #expect(VideoClock([40, 10, 1])?.position == 10)
  }

  @Test func `times read like a player's`() {
    #expect(VideoGesture.time(65) == "1:05")
    #expect(VideoGesture.time(3725) == "1:02:05")
    #expect(VideoGesture.change(-15) == "−0:15")
    #expect(VideoGesture.change(90) == "+1:30")
  }

  private enum Step: CaseIterable { case swipe, leave, comeBack, controlCenter, end }

  @Test func `brightness goes back after every order of swipes, trips away and endings`() {
    func explore(_ state: VideoBrightness, screen: CGFloat, own: CGFloat, away: Bool, depth: Int) {
      guard depth > 0 else { return }
      for step in Step.allCases {
        var (next, screen, own, away) = (state, screen, own, away)
        switch step {
        case .swipe: screen = next.chose(0.9, over: screen) ?? screen
        case .leave: (screen, away) = (next.left() ?? screen, true)
        case .comeBack: (screen, away) = (next.returned(to: screen) ?? screen, false)
        case .controlCenter where away: (screen, own) = (0.7, 0.7)
        case .end:
          screen = next.ended() ?? screen
          #expect(screen == own)
          continue
        default: continue
        }
        if away { #expect(screen == own) }
        explore(next, screen: screen, own: own, away: away, depth: depth - 1)
      }
    }
    explore(VideoBrightness(), screen: 0.4, own: 0.4, away: false, depth: 8)
  }

  @Test func `a chosen brightness returns with the person and never goes fully dark`() {
    var level = VideoBrightness()
    #expect(level.chose(0, over: 0.4) == 0.01)
    #expect(level.left() == 0.4)
    #expect(level.returned(to: 0.4) == 0.01)
    #expect(level.ended() == 0.4)
  }
}
