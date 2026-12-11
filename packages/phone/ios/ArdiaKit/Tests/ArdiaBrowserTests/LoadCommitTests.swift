import Foundation
import Testing
#if canImport(UIKit)
import WebKit
#endif
@testable import ArdiaBrowser

@Suite struct LoadCommitTests {
  @Test func `a load that starts has not committed until WebKit commits it`() {
    #expect(!PageLoadCommit.after(loading: true, wasLoading: false, committed: true))
    #expect(!PageLoadCommit.after(loading: true, wasLoading: true, committed: false))
    #expect(PageLoadCommit.after(loading: true, wasLoading: true, committed: true), "the commit came during the load")
  }

  @Test func `a load that stops or fails before it commits leaves the page it was showing committed`() {
    #expect(PageLoadCommit.after(loading: false, wasLoading: true, committed: false))
    #expect(PageLoadCommit.after(loading: false, wasLoading: false, committed: true))
  }

  #if canImport(UIKit)
  @MainActor
  @Test func `stopping a provisional load leaves zoom available on the committed page`() async throws {
    let fixture = try NightShadeEngineFixture()
    defer { fixture.cleanUp() }
    let committed = try #require(URL(string: "https://committed.example/"))
    let pending = try #require(URL(string: "\(BrowserURL.browseScheme)://pending/hold"))
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = .nonPersistent()
    let responses = HeldResponses()
    configuration.setURLSchemeHandler(responses, forURLScheme: BrowserURL.browseScheme)
    let tab = fixture.engine.tabs.open(.url(committed), isPrivate: false)
    let page = WebTab(id: tab.id, engine: fixture.engine, url: committed, popupConfiguration: configuration)
    page.makeLive()
    defer { page.discard() }

    #expect(page.loadHTML("<p>Committed page</p>", baseURL: committed))
    try await NightShadePages.waitUntil("committed page finished") { page.committedDocuments == 1 && !page.isLoading }
    page.load(pending)
    try #require(await responses.waitUntilHolding(within: .seconds(5)))
    let generation = page.navigationGeneration
    #expect(page.setPageZoom(1.5, expectedURL: committed.absoluteString, expectedGeneration: generation) == nil)

    page.stopLoading()

    #expect(page.setPageZoom(1.5, expectedURL: committed.absoluteString, expectedGeneration: page.navigationGeneration) == 1.5)
    #expect(fixture.engine.preferences.settings(for: "committed.example").pageZoom == 1.5)
  }
  #endif

  @Test func `a URL change while nothing loads is a same-document route, and one during a load is not`() {
    #expect(PageLoadCommit.sameDocument(loading: false, hadURL: true), "pushState, replaceState or a hash route")
    #expect(!PageLoadCommit.sameDocument(loading: true, hadURL: true), "a provisional load keeps the page it shows until it commits")
    #expect(!PageLoadCommit.sameDocument(loading: false, hadURL: false), "the first URL")
  }
}
