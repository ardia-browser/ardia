import Testing
@testable import ArdiaDesign

@Suite struct BarButtonsTests {
  @Test func `a missing or unknown stored choice reads as the + button`() {
    #expect(BarButtons(stored: nil) == .newTab)
    #expect(BarButtons(stored: "arrows") == .newTab)
    #expect(BarButtons(stored: "backForward") == .backForward)
  }

  @Test func `the first stored value lands without animation, later ones animate`() {
    var presentation = BarButtonsPresentation(stored: nil)
    #expect(presentation.shown == .newTab)
    #expect(presentation.shown(before: .backForward) == .backForward)
    #expect(presentation.receive(nil, covered: false) == .none)
    #expect(presentation.receive(.backForward, covered: false) == .instant)
    #expect(presentation.shown == .backForward)
    #expect(presentation.receive(.backForward, covered: false) == .none)
    #expect(presentation.shown(before: .newTab) == .backForward)
    #expect(presentation.receive(.newTab, covered: false) == .animated)
    #expect(presentation.shown == .newTab)
  }

  @Test func `a choice made under Settings waits and animates once the bar is uncovered`() {
    var presentation = BarButtonsPresentation(stored: .newTab)
    #expect(presentation.receive(.backForward, covered: true) == .none)
    #expect(presentation.shown == .newTab)
    #expect(presentation.pending == .backForward)
    #expect(presentation.uncover() == .animated)
    #expect(presentation.shown == .backForward)
    #expect(presentation.uncover() == .none)
  }

  @Test func `switching back and forth while covered leaves nothing to animate`() {
    var presentation = BarButtonsPresentation(stored: .newTab)
    _ = presentation.receive(.backForward, covered: true)
    _ = presentation.receive(.newTab, covered: true)
    #expect(presentation.pending == nil)
    #expect(presentation.uncover() == .none)
    #expect(presentation.shown == .newTab)
  }

  @Test func `a value that arrives while covered before anything was stored lands at once`() {
    var presentation = BarButtonsPresentation(stored: nil)
    #expect(presentation.receive(.backForward, covered: true) == .instant)
    #expect(presentation.uncover() == .none)
  }
}
