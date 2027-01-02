import ArdiaShell
import ArdiaTestSupport
import Foundation
import Testing
import WebKit
@testable import ArdiaRuntime
@testable import ArdiaWeb

@Suite("Page zoom", .serialized, .loadsPages, .timeLimit(.minutes(5)))
struct PageZoomTests {
  @Test("A page that forbids zooming can still be pinched, as in Safari", arguments: ["user-scalable=no", "maximum-scale=1"])
  func pinchWorksWhereThePageForbidsIt(limit: String) async throws {
    let session = WebSession(
      snapshots: TabSnapshotStore(directory: nil), downloads: DownloadCenter(directory: nil), sessions: SessionStateStore(directory: nil))
    let window = try PageWindow()
    defer { window.close() }
    let webView = try window.show(WKWebView(frame: .zero, configuration: session.configuration(isPrivate: true)))
    webView.loadHTMLString(
      "<meta name=viewport content='width=device-width, initial-scale=1, \(limit)'><body style='height:3000px'>Fixed</body>", baseURL: nil)
    while webView.isLoading || webView.scrollView.contentSize.height < 3000 {
      try await Task.sleep(for: .milliseconds(50))
    }
    #expect(webView.scrollView.maximumZoomScale > webView.scrollView.minimumZoomScale)
    #expect(webView.scrollView.pinchGestureRecognizer?.isEnabled == true)
    #expect(webView.scrollView.zoomScale == webView.scrollView.minimumZoomScale)
  }

  @Test("Open pages follow a new default zoom, and a site set to 100 percent keeps it")
  func openPagesFollowTheDefault() async throws {
    let server = try await SiteServer()
    defer { server.stop() }
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, _) = await scratch.openRuntime()
    let defaults = ScratchDefaults()
    let model = AppModel(core: runtime), sites = SiteStore(defaults: defaults), web = ClearOnLeavingTests.session(in: nil)
    web.sites = sites
    web.attach(model)
    defer { web.closeAllPages() }
    let source = LivePageMenuSource(
      model: model, runtime: runtime, sync: SyncCoordinator(runtime: runtime, paths: scratch.paths, deviceName: "iPhone"),
      currentSpace: { nil }, web: web, sites: sites,
      nightShade: NightShadeController(sites: sites, globalMode: { .disabled }, webViews: { [] }, defaults: defaults),
      translation: TranslationPreferences(runtime: nil, defaults: defaults))
    let home = try server.address("/untitled")
    try runtime.apply(.open(url: home.absoluteString, isPrivate: false, fromAnotherApp: false), nowMs: 1)
    model.refreshTabs()
    let window = try PageWindow()
    defer { window.close() }
    web.defaultZoom = PageZoom(percent: 125)
    let tab = try window.show(web.show(try #require(model.selectedTab)))
    try await StoppedRedirectTests.waitUntil("the first page") { tab.lastCommittedURL == home && !tab.state.isLoading }
    #expect(tab.state.zoom.percent == 125)
    #expect(tab.webView?.pageScale == 1.25)

    web.defaultZoom = PageZoom(percent: 150)
    #expect(tab.state.zoom.percent == 150)
    #expect(tab.webView?.pageScale == 1.5)
    #expect(source.facts?.site.defaultZoomPercent == 150)
    #expect(sites.sites.isEmpty)

    source.perform(.setZoom(percent: 100))
    #expect(tab.state.zoom == .standard)
    #expect(tab.webView?.pageScale == 1)
    let other = try server.address("/late", host: "localhost")
    server.redirects["/redirect"] = other
    tab.load(try server.address("/redirect"))
    try await StoppedRedirectTests.waitUntil("another site to be on its way") { tab.webView?.url == other }
    web.defaultZoom = PageZoom(percent: 200)
    #expect(tab.state.zoom == .standard)
    #expect(tab.webView?.pageScale == 1)
    tab.stopLoading()
    try await StoppedRedirectTests.waitUntil("Stop to end the load", seconds: 5) { !tab.state.isLoading && tab.state.url == home }
    #expect(tab.state.zoom == .standard)

    source.perform(.setZoom(percent: 200))
    #expect(sites.sites.isEmpty)
    web.defaultZoom = .standard
    #expect(tab.state.zoom == .standard)
    await runtime.close()
  }
}
