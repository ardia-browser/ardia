import Testing
@testable import ArdiaWeb

@Suite struct MediaDepartureTests {
  @Test func `with Keep Playing on, leaving pauses nothing and checks nothing later`() {
    var departure = MediaDeparture()
    #expect(departure.left(keepsPlaying: true, pictureInPictureSupported: true) == nil)
    #expect(departure.afterGrace(1, keepsPlaying: true) == nil)
  }

  @Test func `with Keep Playing off, a full-screen video is spared so WebKit can float it, then checked after the grace`() throws {
    var departure = MediaDeparture()
    let leaving = try #require(departure.left(keepsPlaying: false, pictureInPictureSupported: true))
    #expect(leaving.now == .pauseUnlessFloatingOrFullScreen)
    let departed = try #require(leaving.checkAfterGrace)
    #expect(departure.afterGrace(departed, keepsPlaying: false) == .pauseUnlessFloating)
  }

  @Test func `without Picture in Picture on the device, leaving pauses everything at once`() {
    var departure = MediaDeparture()
    #expect(departure.left(keepsPlaying: false, pictureInPictureSupported: false) == MediaDeparture.Leaving(now: .pauseUnlessFloating, checkAfterGrace: nil))
  }

  @Test func `coming back before the grace ends cancels the later pause`() throws {
    var departure = MediaDeparture()
    let departed = try #require(departure.left(keepsPlaying: false, pictureInPictureSupported: true)?.checkAfterGrace)
    departure.returned()
    #expect(departure.afterGrace(departed, keepsPlaying: false) == nil)
  }

  @Test func `only the latest trip away gets its later pause`() throws {
    var departure = MediaDeparture()
    let first = try #require(departure.left(keepsPlaying: false, pictureInPictureSupported: true)?.checkAfterGrace)
    departure.returned()
    let second = try #require(departure.left(keepsPlaying: false, pictureInPictureSupported: true)?.checkAfterGrace)
    #expect(departure.afterGrace(first, keepsPlaying: false) == nil)
    #expect(departure.afterGrace(second, keepsPlaying: false) == .pauseUnlessFloating)
  }

  @Test func `turning Keep Playing on during the grace keeps the video playing`() throws {
    var departure = MediaDeparture()
    let departed = try #require(departure.left(keepsPlaying: false, pictureInPictureSupported: true)?.checkAfterGrace)
    #expect(departure.afterGrace(departed, keepsPlaying: true) == nil)
  }
}
