import CoreGraphics
import Testing
@testable import ArdiaStart

struct StartLeadingTests {
  @Test(arguments: [
    (true, false, StartLeading.tabs),
    (true, true, StartLeading.tabs),
    (false, true, StartLeading.spaces),
    (false, false, StartLeading.archive),
  ])
  func `the leading circle follows tabs and sync`(hasTabs: Bool, sync: Bool, expected: StartLeading) {
    #expect(StartLeading.choose(hasTabs: hasTabs, syncEnabled: sync) == expected)
  }

  @Test func `leading labels and symbols match the spec`() {
    #expect(StartLeading.tabs.symbol == "square.on.square")
    #expect(StartLeading.spaces.symbol == "laptopcomputer")
    #expect(StartLeading.archive.symbol == "archivebox")
  }
}

struct StartPlusMenuTests {
  @Test func `the regular plus menu offers only Incognito and Reopen`() {
    #expect(StartPlusMenuItem.items(incognito: false, canReopen: true) == [.newIncognitoTab, .reopenClosedTab])
    #expect(StartPlusMenuItem.items(incognito: false, canReopen: false) == [.newIncognitoTab])
  }

  @Test func `the incognito plus menu leads with New Tab`() {
    #expect(StartPlusMenuItem.items(incognito: true, canReopen: false) == [.newTab, .newIncognitoTab])
  }
}

struct StartGeometryTests {
  @Test func `the plus stretches across the span and never drops below 77`() {
    #expect(StartPlusWidth.width(span: 402 - 76, control: 48, gap: 12) == 206)
    #expect(StartPlusWidth.width(span: 200, control: 48, gap: 16) == 77)
  }

  @Test func `the icon toy damps travel and tilts with sideways drag`() {
    let small = StartIconToy.offset(for: CGSize(width: 10, height: 0))
    #expect(abs(small.width - 7.2) < 0.05)
    let far = StartIconToy.offset(for: CGSize(width: 5000, height: -5000))
    #expect(far.width <= 180 && far.width > 179)
    #expect(far.height >= -180 && far.height < -179)
    #expect(abs(StartIconToy.tilt(for: CGSize(width: 90, height: 0)) - 5) < 0.001)
  }
}
