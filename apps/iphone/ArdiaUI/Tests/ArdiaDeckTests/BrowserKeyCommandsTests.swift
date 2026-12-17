import ArdiaDesign
import ArdiaShell
import Foundation
import SwiftUI
import Testing
@testable import ArdiaDeck

@MainActor
final class RecordingPage: PageCommands {
  var info: PageInfo?
  private(set) var calls: [String] = []

  init(tabID: String, canGoBack: Bool = false, canGoForward: Bool = false) {
    info = PageInfo(
      tabID: tabID, url: URL(string: "https://example.com/"), title: "Example", host: "example.com", isPrivate: false, isNotSecure: false,
      isLoading: false, hasFailed: false, canGoBack: canGoBack, canGoForward: canGoForward, canFind: true, shareableURL: nil,
      isReaderAvailable: false, isReaderShown: false, zoomPercent: 100, canZoomIn: true, canZoomOut: true, isDesktopSite: false,
      canPrint: true, canSummarize: false)
  }

  var pageInfo: PageInfo? { info }
  var pageHasApp: Bool { false }
  func find() { calls.append("find") }
  func reload() { calls.append("reload") }
  func stop() { calls.append("stop") }
  func goBack() { calls.append("back") }
  func goForward() { calls.append("forward") }
  func share() {}
  func toggleReader() { calls.append("reader") }
  func zoom(_ change: PageZoomChange) { calls.append("zoom \(change)") }
  func setDesktopSite(_ enabled: Bool) {}
  func print() {}
  func summarize() {}
  func openInApp() {}
}

@Observable
final class RecordingPageMenu: PageMenuSource {
  var facts: PageMenuFacts?
  private(set) var actions: [PageMenuAction] = []

  init(sync: PageMenuSync, isPrivate: Bool = false) {
    facts = PageMenuFacts(url: "https://example.com/2", title: "Tab 2", isWebPage: true, isPrivate: isPrivate, sync: sync, site: SiteFacts(host: "example.com"))
  }

  func perform(_ action: PageMenuAction) { actions.append(action) }
}

struct BrowserKeyCommandsTests {
  let app: AppModel
  let deck: DeckModel
  let page: RecordingPage
  let keys: BrowserKeyCommands

  init() {
    let tabs = (1...4).map { CoreTab(id: "t\($0)", url: "https://example.com/\($0)", title: "Tab \($0)", isPrivate: false, lastActiveMs: Int64($0)) }
      + [CoreTab(id: "p1", url: "https://secret.example/", title: "Secret", isPrivate: true, lastActiveMs: 9)]
    app = AppModel(core: PreviewCoreServices(tabs: tabs, selectedId: "t2"), haptics: Haptics(recordsPlayed: true))
    deck = DeckModel(source: ShellDeckSource(model: app), app: app)
    page = RecordingPage(tabID: "t2", canGoBack: true)
    app.pageCommands = page
    keys = BrowserKeyCommands(deck: deck)
    app.selectTab(id: "t2")
  }

  @Test func `page shortcuts reach the page shown and follow what it can do`() {
    #expect(app.shell.surface == .browsing)
    keys.perform(.reload)
    keys.perform(.back)
    keys.perform(.forward)
    keys.perform(.find)
    #expect(page.calls == ["reload", "back", "find"])
    #expect(!keys.isEnabled(.forward))
    app.send(.openDeck)
    #expect(!keys.isEnabled(.reload))
  }

  @Test func `closing a tab shows no toast and Reopen Closed Tab shows it again`() {
    #expect(!keys.isEnabled(.reopenClosedTab))
    keys.perform(.closeTab)
    #expect(!app.tabs.tabs.contains { $0.id == "t2" })
    #expect(app.toasts.current == nil)
    #expect(keys.isEnabled(.reopenClosedTab))
    keys.perform(.reopenClosedTab)
    #expect(app.tabs.tabs.contains { $0.url == "https://example.com/2" })
    #expect(app.selectedTab?.url == "https://example.com/2")
    #expect(app.shell.surface == .browsing)
  }

  @Test(arguments: [(1, "t1"), (3, "t3"), (4, "t4"), (9, "t4")])
  func `command and a number shows that tab in the deck's order`(number: Int, id: String) {
    keys.perform(.showTab(number))
    #expect(app.selectedTab?.id == id)
  }

  @Test func `numbers count only the tabs on the side you're on`() {
    #expect(!keys.isEnabled(.showTab(5)))
    app.selectTab(id: "p1")
    #expect(keys.tab(number: 1)?.id == "p1")
    #expect(!keys.isEnabled(.showTab(2)))
    #expect(keys.isEnabled(.showTab(9)))
  }

  @Test func `new tabs open search in the right mode and open location starts from the page address`() {
    keys.perform(.newIncognitoTab)
    #expect(app.shell.search?.incognito == true)
    #expect(app.isIncognito)
    app.send(.closeSearch)
    keys.perform(.newTab)
    #expect(app.shell.search?.incognito == false)
    app.send(.closeSearch)
    keys.perform(.openLocation)
    #expect(app.shell.search?.query == "https://example.com/2")
  }

  @Test func `shortcuts wait while search, a sheet or onboarding is in front`() {
    app.send(.openSearch(SearchSession(anchor: nil)))
    #expect(!keys.isEnabled(.newTab))
    #expect(!keys.isEnabled(.closeTab))
    app.send(.closeSearch)
    app.send(.present(.settings(page: nil)))
    #expect(!keys.isEnabled(.showAllTabs))
    keys.perform(.closeTab)
    #expect(app.tabs.tabs.contains { $0.id == "t2" })
    app.send(.dismissSheet)
    app.send(.beginOnboarding)
    #expect(!keys.isEnabled(.reload))
  }

  @Test func `show all tabs toggles the deck`() {
    keys.perform(.showAllTabs)
    #expect(app.shell.surface == .deck)
    keys.perform(.showAllTabs)
    #expect(app.shell.surface == .browsing)
  }

  @Test func `every shortcut is unique`() {
    let all = BrowserKeyCommand.all
    let combos = all.map { "\($0.key.character)-\($0.modifiers.rawValue)" }
    #expect(Set(combos).count == all.count)
    #expect(Set(all.map(\.title)).count == all.count)
  }

  @Test func `next and previous tab wrap around the tabs on this side`() {
    keys.perform(.nextTab)
    #expect(app.selectedTab?.id == "t3")
    keys.perform(.previousTab)
    keys.perform(.previousTab)
    keys.perform(.previousTab)
    #expect(app.selectedTab?.id == "t4")
    app.selectTab(id: "p1")
    #expect(!keys.isEnabled(.nextTab))
    #expect(!keys.isEnabled(.previousTab))
    app.selectTab(id: "t1")
    app.send(.openDeck)
    #expect(!keys.isEnabled(.nextTab))
  }

  @Test func `reader and zoom follow what the page can do`() {
    #expect(!keys.isEnabled(keys.readerCommand))
    page.info?.isReaderAvailable = true
    #expect(keys.readerCommand.title == "Show Reader")
    #expect(keys.isEnabled(keys.readerCommand))
    page.info?.isReaderShown = true
    #expect(keys.readerCommand.title == "Hide Reader")
    #expect(!keys.isEnabled(.actualSize))
    page.info?.canZoomIn = false
    page.info?.zoomPercent = 300
    #expect(!keys.isEnabled(.zoomIn))
    #expect(keys.isEnabled(.actualSize))
    keys.perform(.zoomIn)
    keys.perform(.zoomOut)
    keys.perform(.actualSize)
    keys.perform(keys.readerCommand)
    #expect(page.calls == ["zoom zoomOut", "zoom reset", "reader"])
  }

  @Test(arguments: [
    (PageMenuSync.notOffered, false, false),
    (.notPaired, false, true),
    (.paired(devices: [], isPinned: false), false, true),
    (.paired(devices: [], isPinned: true), false, false),
    (.paired(devices: [], isPinned: false), true, false),
  ])
  func `add bookmark is offered only while the page is not bookmarked`(sync: PageMenuSync, isPrivate: Bool, enabled: Bool) {
    let menu = RecordingPageMenu(sync: sync, isPrivate: isPrivate)
    let keys = BrowserKeyCommands(deck: deck, pageMenu: menu)
    #expect(keys.isEnabled(.addBookmark) == enabled)
    keys.perform(.addBookmark)
    #expect(menu.actions == (enabled ? [.togglePin] : []))
  }

  @Test func `settings and the library open over any surface but wait for search`() {
    keys.perform(.settings)
    #expect(app.shell.sheet == .settings(page: nil))
    app.send(.dismissSheet)
    keys.perform(.showLibrary(.downloads))
    #expect(app.shell.sheet == .library(.downloads))
    app.send(.dismissSheet)
    app.send(.openSearch(SearchSession(anchor: nil)))
    #expect(!keys.isEnabled(.settings))
    #expect(!keys.isEnabled(.showLibrary(.history)))
  }

  @Test func `stop works only while the page loads`() {
    #expect(!keys.isEnabled(.stop))
    keys.perform(.stop)
    page.info?.isLoading = true
    keys.perform(.stop)
    #expect(page.calls == ["stop"])
  }
}
