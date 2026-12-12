import Foundation
import Synchronization
import Testing
@testable import ArdiaShell

final class RoutingCore: CoreServices {
  let base = PreviewCoreServices.demo()
  let searches: (any OmniboxServices)?
  let report: OutboxReport
  let ingests = Mutex(0)
  let ingestTakes = Mutex(Duration.zero)
  let clock = Mutex(ContinuousClock.now)

  init(report: OutboxReport, searches: Bool) {
    self.report = report
    self.searches = searches ? PreviewOmnibox() : nil
  }

  func validateExternalUrl(_ text: String, source: UrlSource) throws(CoreError) -> ValidatedUrl {
    try base.validateExternalUrl(text, source: source)
  }

  func displayUrl(_ url: String) -> DisplayUrl { base.displayUrl(url) }
  func tabsSnapshot() -> CoreTabsSnapshot { base.tabsSnapshot() }
  func apply(_ action: CoreTabAction, nowMs: Int64) throws(CoreError) -> CoreTabsSnapshot { try base.apply(action, nowMs: nowMs) }
  func ingestOutbox() async throws(CoreError) -> UInt32 { report.applied }

  func ingestOutboxReport() async throws(CoreError) -> OutboxReport {
    ingests.withLock { $0 += 1 }
    let takes = ingestTakes.withLock { $0 }
    clock.withLock { $0 += takes }
    return report
  }

  func checkpoint() async throws(CoreError) { try await base.checkpoint() }
  func trimMemory() { base.trimMemory() }
  func close() async { await base.close() }
  func events() -> AsyncStream<CoreEvent> { base.events() }
  var omnibox: (any OmniboxServices)? { searches }
}

struct DeepLinkRoutingTests {
  let core: RoutingCore
  let model: AppModel
  let finished: AsyncStream<Void>

  init(report: OutboxReport, searches: Bool) {
    core = RoutingCore(report: report, searches: searches)
    let (stream, continuation) = AsyncStream.makeStream(of: Void.self)
    finished = stream
    model = AppModel(
      core: core, signer: SignedWith(key: "secret"), background: AwaitedBackgroundWork(finished: continuation),
      now: { [core] in core.clock.withLock { $0 } }, toastClock: ManualClock())
  }

  init() {
    self.init(report: OutboxReport(), searches: true)
  }

  func open(_ text: String) throws {
    model.receive(url: try #require(URL(string: text)))
  }

  func backgroundWorkFinished() async {
    for await _ in finished { break }
  }

  @Test(arguments: [
    ("ardia://search?q=swift", ReceivedLink(link: .search(query: "swift"), origin: .unsignedDeepLink)),
    ("ardia://SEARCH?q=swift&key=secret", ReceivedLink(link: .search(query: "swift"), origin: .signedDeepLink)),
    ("ardia://search?q=%20%20", ReceivedLink(link: .search(query: nil), origin: .unsignedDeepLink)),
    ("ardia://voice", ReceivedLink(link: .search(query: nil), origin: .unsignedDeepLink)),
    ("ardia://voice?key=secret", ReceivedLink(link: .voiceSearch, origin: .signedDeepLink)),
    ("ardia://incognito", ReceivedLink(link: .search(query: nil), origin: .unsignedDeepLink)),
    ("ardia://incognito?key=secret", ReceivedLink(link: .incognito, origin: .signedDeepLink)),
    ("ardia://mac-tabs", ReceivedLink(link: .macTabs, origin: .unsignedDeepLink)),
    ("ardia://inbox", ReceivedLink(link: .inbox, origin: .unsignedDeepLink)),
    ("ardia://downloads", ReceivedLink(link: .downloads, origin: .unsignedDeepLink)),
    ("ardia://Downloads/?key=secret", ReceivedLink(link: .downloads, origin: .signedDeepLink)),
    ("ardia://tab/DEMO-2", ReceivedLink(link: .tab(id: "demo-2"), origin: .unsignedDeepLink)),
  ])
  func `every app host parses to the Expo route`(text: String, expected: ReceivedLink) throws {
    let intake = LinkIntake(core: PreviewCoreServices(), signer: SignedWith(key: "secret"))
    #expect(try intake.receive(url: #require(URL(string: text))).get() == expected)
  }

  @Test func `an unsigned search only fills the search field`() throws {
    try open("ardia://search?q=swift%20testing")
    #expect(model.shell.search?.query == "swift testing")
    #expect(model.tabs.tabs.count == 2)
  }

  @Test func `a signed search runs at once in a new tab`() throws {
    model.send(.present(.archive))
    try open("ardia://search?q=swift%20testing&key=secret")
    #expect(model.shell.search == nil)
    #expect(model.shell.sheet == nil)
    #expect(model.shell.surface == .browsing)
    #expect(model.selectedTab?.url == "https://www.google.com/search?q=swift%20testing")
  }

  @Test func `a signed search without an omnibox falls back to the field`() throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(), searches: false)
    try routing.open("ardia://search?q=swift&key=secret")
    #expect(routing.model.shell.search?.query == "swift")
    #expect(routing.model.tabs.tabs.count == 2)
  }

  @Test func `unsigned voice and incognito only open the plain field`() throws {
    try open("ardia://voice")
    #expect(model.shell.cover == nil)
    #expect(model.shell.search?.incognito == false)
    try open("ardia://incognito")
    #expect(model.shell.search?.incognito == false)
    #expect(!model.isIncognito)
  }

  @Test func `signed incognito opens an incognito field and signed voice leaves incognito`() throws {
    try open("ardia://incognito?key=secret")
    #expect(model.shell.search?.incognito == true)
    #expect(model.isIncognito)
    try open("ardia://voice?key=secret")
    #expect(model.shell.cover == .voiceSearch)
    #expect(!model.isIncognito)
  }

  @Test func `an open link closes what covers the page`() throws {
    model.send(.present(.library(.history)))
    model.send(.present(.archive))
    try open("ardia://open?url=https%3A%2F%2Fexample.com%2F")
    #expect(model.shell.sheet == nil)
    #expect(model.shell.pending == nil)
    #expect(model.selectedTab?.url == "https://example.com/")
    #expect(model.shell.surface == .browsing)
  }

  @Test func `a tab link switches to an open tab`() throws {
    model.send(.present(.archive))
    try open("ardia://tab/demo-2")
    #expect(model.selectedTab?.id == "demo-2")
    #expect(model.shell.sheet == nil)
    #expect(model.shell.surface == .browsing)
  }

  @Test func `a tab link restores an archived tab`() throws {
    var asked: [String] = []
    let core = core
    model.restoreArchivedTab = { id in
      asked.append(id)
      return (try? core.apply(.open(url: "https://restored.example/", isPrivate: false, fromAnotherApp: false), nowMs: 9)) != nil
    }
    try open("ardia://tab/archived-7")
    #expect(asked == ["archived-7"])
    #expect(model.selectedTab?.url == "https://restored.example/")
    #expect(model.shell.surface == .browsing)
  }

  @Test func `a tab link to a tab that is gone changes nothing`() throws {
    try open("ardia://tab/gone-1")
    #expect(model.shell.surface == .start)
    #expect(model.toasts.current == nil)
    #expect(model.tabs.tabs.count == 2)
  }

  @Test(arguments: ["ardia://downloads/report.pdf", "ardia://downloads?url=https%3A%2F%2Fexample.com", "ardia://downloads?key=secret&open=1"])
  func `a downloads link with anything extra is refused`(text: String) throws {
    let intake = LinkIntake(core: PreviewCoreServices(), signer: SignedWith(key: "secret"))
    #expect(throws: LinkRefusal.badParameter) { try intake.receive(url: #require(URL(string: text))).get() }
  }

  @Test func `a downloads link closes search and opens Downloads`() throws {
    model.send(.openSearch(SearchSession(anchor: nil, query: "swift")))
    try open("ardia://downloads")
    #expect(model.shell.search == nil)
    #expect(model.shell.sheet == .library(.downloads))
  }

  @Test func `an unsigned tab link never switches to a private tab`() throws {
    let snapshot = try core.apply(.open(url: "https://private.example/", isPrivate: true, fromAnotherApp: false), nowMs: 9)
    let privateID = try #require(snapshot.tabs.first(where: \.isPrivate)?.id)
    model.refreshTabs()
    model.selectTab(id: "demo-1")
    try open("ardia://tab/\(privateID)")
    #expect(model.selectedTab?.id == "demo-1")
    #expect(!model.isIncognito)
    #expect(model.lastRefusal == .badParameter)
    try open("ardia://tab/\(privateID)?key=secret")
    #expect(model.selectedTab?.id == privateID)
    #expect(model.isIncognito)
  }

  @Test func `mac tabs open Spaces when sync is on and sync settings when it is off`() throws {
    try open("ardia://mac-tabs")
    #expect(model.shell.sheet == .settings(page: "sync"))
    let synced = DeepLinkRoutingTests()
    synced.model.isSyncEnabled = { true }
    try synced.open("ardia://mac-tabs")
    #expect(synced.model.shell.sheet == .spaces)
  }

  @Test func `the inbox opens the deck when it opened tabs`() async throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(applied: 2), searches: true)
    routing.model.send(.present(.archive))
    try routing.open("ardia://inbox")
    await routing.backgroundWorkFinished()
    #expect(routing.core.ingests.withLock { $0 } == 1)
    #expect(routing.model.shell.surface == .deck)
    #expect(routing.model.shell.sheet == nil)
  }

  @Test func `an inbox that takes longer than the link deadline leaves the screen alone`() async throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(applied: 2), searches: true)
    routing.core.ingestTakes.withLock { $0 = AppModel.linkDeadline + .milliseconds(1) }
    try routing.open("ardia://inbox")
    await routing.backgroundWorkFinished()
    #expect(routing.core.ingests.withLock { $0 } == 1)
    #expect(routing.model.shell.surface == .start)
  }

  @Test func `an inbox that finishes inside the deadline still opens the deck`() async throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(applied: 2), searches: true)
    routing.core.ingestTakes.withLock { $0 = AppModel.linkDeadline }
    try routing.open("ardia://inbox")
    await routing.backgroundWorkFinished()
    #expect(routing.model.shell.surface == .deck)
  }

  @Test func `a newer link wins over an inbox still being read`() async throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(applied: 2), searches: true)
    try routing.open("ardia://inbox")
    try routing.open("ardia://search?q=later")
    await routing.backgroundWorkFinished()
    #expect(routing.core.ingests.withLock { $0 } == 1)
    #expect(routing.model.shell.surface != .deck)
  }

  @Test func `an empty inbox stays where it is`() async throws {
    try open("ardia://inbox")
    await backgroundWorkFinished()
    #expect(core.ingests.withLock { $0 } == 1)
    #expect(model.shell.surface == .start)
  }

  @Test func `the inbox is read during onboarding but the deck waits`() async throws {
    let routing = DeepLinkRoutingTests(report: OutboxReport(applied: 1), searches: true)
    routing.model.send(.beginOnboarding)
    try routing.open("ardia://inbox")
    await routing.backgroundWorkFinished()
    #expect(routing.model.heldLink == nil)
    #expect(routing.core.ingests.withLock { $0 } == 1)
    #expect(routing.model.shell.surface == .start)
    #expect(routing.model.shell.isOnboarding)
  }

  @Test func `only the last link waits through onboarding`() throws {
    model.send(.beginOnboarding)
    try open("ardia://search?q=first")
    try open("ardia://mac-tabs")
    #expect(model.heldLink?.link == .macTabs)
    model.send(.finishOnboarding)
    #expect(model.shell.sheet == .settings(page: "sync"))
    #expect(model.shell.search == nil)
  }
}
