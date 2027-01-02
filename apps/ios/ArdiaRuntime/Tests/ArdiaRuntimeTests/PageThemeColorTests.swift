import ArdiaDesign
import Testing
import UIKit
import WebKit
@testable import ArdiaWeb

@Suite(.serialized, .loadsPages, .timeLimit(.minutes(2))) struct PageThemeColorTests {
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

  nonisolated struct Page: Sendable {
    let theme: String
    var style = ""
    var content = ""
    let tone: PageTone
  }

  nonisolated static let pages = [
    Page(theme: "#111111", style: "body { background: #ffffff }", tone: .light),
    Page(theme: "#ffffff", style: "body { background: #111111 }", tone: .dark),
    Page(theme: "#111111", style: "#app { background: #111111; height: 2000px }", content: "<div id='app'></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } #menu { background: #111111; position: fixed; inset: 0; visibility: hidden }",
      content: "<div id='menu'></div>", tone: .light),
    Page(
      theme: "#111111", style: "body { background: #ffffff } #app { background: #111111; position: fixed; inset: 0 }",
      content: "<div id='app'></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } #app { background: linear-gradient(#111111, #222222); height: 2000px }",
      content: "<div id='app'></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } div { height: 2000px } #app { background: #111111 } #veil { background: rgba(180, 180, 180, 0.6) }",
      content: "<div id='app'><div id='veil'></div></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } section { position: fixed; inset: 0 } #wrap { display: contents } #app { background: #111111; height: 2000px }",
      content: "<section></section><div id='wrap'><div id='app'></div></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } #app { background: linear-gradient(#111111, #222222) #ffffff; height: 2000px }",
      content: "<div id='app'></div>", tone: .dark),
    Page(
      theme: "#111111", style: "body { background: #ffffff } #loader { background: #111111; position: fixed; inset: 0; opacity: 0.97; pointer-events: none }",
      content: "<div id='loader'></div>", tone: .light),
    Page(theme: "#111111", tone: .dark),
  ]

  @Test("The bar follows what the page paints, and its theme color when it paints nothing", arguments: pages)
  func barTone(page: Page) async throws {
    let session = WebSession(snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let tab = WebTab(id: "shop", isPrivate: true, url: nil, title: "", session: session)
    let window = try PageWindow()
    defer { window.close() }
    tab.makeLive()
    try window.show(tab)
    defer { withExtendedLifetime(session) { tab.discard() } }
    let view = try #require(tab.webView)
    let html = "<title>Ready</title><meta name='theme-color' content='\(page.theme)'><style>body { margin: 0 } \(page.style)</style>\(page.content)"
    view.loadSimulatedRequest(URLRequest(url: try #require(URL(string: "https://shop.example/"))), responseHTML: html)
    try await waitForPage("the \(page.tone) bar") { tab.state.title == "Ready" && !view.isLoading && tab.state.themeColor != nil && tab.state.barTone == page.tone }
    _ = try await view.callAsyncJavaScript(PageSurfaceScript.source(isLoading: false), arguments: [:], in: nil, contentWorld: .defaultClient)
    #expect(tab.state.barTone == page.tone)
  }

  @Test("The bar keeps its tone while the site's next page loads, and follows a page that changes in place")
  func barToneAfterLoading() async throws {
    let site = try await SiteServer()
    defer { site.stop() }
    let look = "<!doctype html><meta name='theme-color' content='#111111'><style>body { background: #ffffff; margin: 0 } #app { background: #111111; height: 2000px }</style>"
    site.pages = ["/first": look + "<title>First</title>", "/second": look + "<title>Second</title><img src='/unanswered'>"]
    site.silentPath = "/unanswered"
    let session = WebSession(snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let tab = WebTab(id: "shop", isPrivate: true, url: nil, title: "", session: session)
    let window = try PageWindow()
    defer { window.close() }
    tab.makeLive()
    try window.show(tab)
    defer { withExtendedLifetime(session) { tab.discard() } }
    let view = try #require(tab.webView)
    func settled() async throws { _ = try await view.callAsyncJavaScript(PageSurfaceScript.source(isLoading: false), arguments: [:], in: nil, contentWorld: .defaultClient) }

    tab.load(try site.address("/first"))
    try await waitForPage("the first page") { tab.state.title == "First" && !view.isLoading && tab.state.barTone == .light }

    _ = try await view.evaluateJavaScript("document.body.innerHTML = '<div id=app></div>'; true")
    tab.scrollViewDidEndDecelerating(view.scrollView)
    try await settled()
    #expect(tab.state.barTone == .dark)

    _ = try await view.evaluateJavaScript("document.body.innerHTML = ''; history.pushState({}, '', '/moved'); true")
    try await waitForPage("the bar after a move in place") { tab.state.barTone == .light }

    tab.load(try site.address("/second"))
    try await waitForPage("the second page") { tab.state.title == "Second" }
    #expect(view.isLoading)
    #expect(tab.state.barTone == .light)
    try await settled()
    #expect(view.isLoading)
    #expect(tab.state.barTone == .light)
  }

  @Test("The bar reads a page that was stopped before all its HTML was parsed")
  func barToneAfterStop() async throws {
    let site = try await SiteServer()
    defer { site.stop() }
    site.pages = ["/slow": "<!doctype html><title>Slow</title><meta name='theme-color' content='#111111'><body style='background: #ffffff'><p>Shown<script src='/unanswered'></script>"]
    site.silentPath = "/unanswered"
    let session = WebSession(snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let tab = WebTab(id: "shop", isPrivate: true, url: nil, title: "", session: session)
    let window = try PageWindow()
    defer { window.close() }
    tab.makeLive()
    try window.show(tab)
    defer { withExtendedLifetime(session) { tab.discard() } }
    tab.load(try site.address("/slow"))
    try await waitForPage("the page to wait for its script") { site.isAsked && tab.state.title == "Slow" }
    tab.stopLoading()
    try await waitForPage("the stopped page's color") { tab.state.themeColor != nil && tab.state.surfaceColor == .white }
    #expect(tab.state.barTone == .light)
  }
}
