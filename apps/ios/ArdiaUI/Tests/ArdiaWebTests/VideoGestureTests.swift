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
    let film = try #require(VideoClock([600, 7200]))
    #expect(film.target(travelled: 400, width: 400) == 780)
    #expect(film.target(travelled: -200, width: 400) == 510)
    let clip = try #require(VideoClock([5, 10]))
    #expect(clip.target(travelled: 400, width: 400) == 10)
    #expect(clip.target(travelled: -400, width: 400) == 0)
    #expect(clip.target(travelled: 100, width: 0) == 5)
  }

  @Test func `a page cannot hand over a clock that makes no sense`() {
    let refused: [Any?] = [nil, "1,2", [1], [1, 2, 3], ["1", 2], [true, 2], [1, 0], [1, -2], [1, Double.infinity], [Double.nan, 2], [1, 1e12]]
    for value in refused { #expect(VideoClock(value) == nil) }
    #expect(VideoClock([-4, 10])?.position == 0)
    #expect(VideoClock([40, 10])?.position == 10)
  }

  @Test func `times read like a player's`() {
    #expect(VideoGesture.time(65) == "1:05")
    #expect(VideoGesture.time(3725) == "1:02:05")
    #expect(VideoGesture.change(-15) == "−0:15")
    #expect(VideoGesture.change(90) == "+1:30")
  }
}
