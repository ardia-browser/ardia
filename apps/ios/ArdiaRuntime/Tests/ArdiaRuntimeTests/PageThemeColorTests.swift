import ArdiaDesign
import Testing
import UIKit
@testable import ArdiaWeb

@Suite struct PageThemeColorTests {
  @Test func aThemeColorTheBarCannotShowClearsThePreviousOne() {
    let session = WebSession(snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let tab = WebTab(id: "theme", isPrivate: true, url: nil, title: "", session: session)
    defer { tab.discard() }
    for cleared in [nil, UIColor.clear, UIColor.red.withAlphaComponent(0.2)] {
      tab.themeChanged(.red)
      #expect(tab.state.themeColor == RGB(red: 1, green: 0, blue: 0))
      #expect(tab.state.tone != nil)
      tab.themeChanged(cleared)
      #expect(tab.state.themeColor == nil)
      #expect(tab.state.tone == nil)
    }
  }
}
