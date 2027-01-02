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
      tab.themeChanged(cleared)
      #expect(tab.state.themeColor == nil)
    }
  }

  @Test("The bar follows what the page paints, and its theme color when it paints nothing", .loadsPages, .timeLimit(.minutes(2)), arguments: [
    ("#111111", "body { background: #ffffff }", "", PageTone.light),
    ("#ffffff", "body { background: #111111 }", "", .dark),
    ("#111111", "#app { background: #111111; height: 2000px }", "<div id='app'></div>", .dark),
    ("#111111", "body { background: #ffffff } #menu { background: #111111; position: fixed; inset: 0; visibility: hidden }", "<div id='menu'></div>", .light),
    ("#111111", "", "", .dark),
  ])
  func barTone(theme: String, style: String, content: String, tone: PageTone) async throws {
    let session = WebSession(snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let tab = WebTab(id: "shop", isPrivate: true, url: nil, title: "", session: session)
    tab.makeLive()
    defer { withExtendedLifetime(session) { tab.discard() } }
    let view = try #require(tab.webView)
    view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
    let html = "<title>Ready</title><meta name='theme-color' content='\(theme)'><style>body { margin: 0 } \(style)</style>\(content)"
    try PageTitleCommitTests.show("https://shop.example/", html, in: view)
    try await waitForPage("the \(tone) bar") { tab.state.title == "Ready" && !view.isLoading && tab.state.themeColor != nil && tab.state.barTone == tone }
    _ = try await view.callAsyncJavaScript(PageSurfaceScript.source, arguments: [:], in: nil, contentWorld: .defaultClient)
    #expect(tab.state.barTone == tone)
  }
}
