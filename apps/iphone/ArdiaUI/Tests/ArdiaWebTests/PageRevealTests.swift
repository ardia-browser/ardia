import Testing
@testable import ArdiaWeb

@Suite struct PageRevealTests {
  @Test func stalledJavaScriptDoesNotHoldThePreviewPastTheDeadline() async {
    var lateFrame: (@Sendable () -> Void)?
    var expired = false
    await PageReveal.wait(forFrames: { lateFrame = $0 }, timeout: { expired = true })
    #expect(expired)
    lateFrame?()
  }

  @Test func readyFramesReleaseThePreviewWithoutWaitingForTheDeadline() async {
    let (clock, tick) = AsyncStream<Void>.makeStream()
    defer { tick.finish() }
    await PageReveal.wait(forFrames: { ready in ready() }, timeout: {
      for await _ in clock {}
    })
  }
}
