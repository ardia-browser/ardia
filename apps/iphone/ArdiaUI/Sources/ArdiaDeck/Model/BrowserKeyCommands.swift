import ArdiaDesign
import ArdiaShell
import Foundation

public struct BrowserKeyCommands {
  public let deck: DeckModel
  public let pageMenu: (any PageMenuSource)?

  public init(controller: DeckController, pageMenu: (any PageMenuSource)?) {
    deck = controller.deck
    self.pageMenu = pageMenu
  }

  init(deck: DeckModel, pageMenu: (any PageMenuSource)? = nil) {
    self.deck = deck
    self.pageMenu = pageMenu
  }

  private var app: AppModel { deck.app }

  private var isReady: Bool {
    !app.shell.isOnboarding && !app.shell.isPresenting && app.shell.search == nil
  }

  private var page: PageInfo? {
    guard isReady, app.shell.surface == .browsing, app.selectedTab?.hasPage == true else { return nil }
    return app.pageCommands?.pageInfo
  }

  private var side: DeckSide {
    (app.selectedTab?.isPrivate ?? app.isIncognito) ? .incognito : .normal
  }

  private var shownTabs: [DeckTab] {
    deck.source.snapshot.tabs(on: side)
  }

  private var pinnableFacts: PageMenuFacts? {
    guard page != nil, let facts = pageMenu?.facts, facts.isWebPage, !facts.isPrivate else { return nil }
    switch facts.sync {
    case .notOffered: return nil
    case .notPaired: return facts
    case .paired(_, let isPinned): return isPinned ? nil : facts
    }
  }

  public var readerCommand: BrowserKeyCommand {
    .reader(isShown: page?.isReaderShown == true)
  }

  private var closingID: String? {
    guard isReady else { return nil }
    return app.shell.surface == .deck ? deck.focusedTab?.id : app.selectedTab?.id
  }

  public func isEnabled(_ command: BrowserKeyCommand) -> Bool {
    switch command {
    case .newTab, .newIncognitoTab, .openLocation, .showAllTabs: isReady
    case .closeTab: closingID != nil
    case .reopenClosedTab: isReady && deck.source.snapshot.canReopen
    case .reload: page != nil
    case .find: page?.canFind == true
    case .back: page?.canGoBack == true
    case .forward: page?.canGoForward == true
    case .showTab(let number): isReady && tab(number: number) != nil
    case .nextTab: neighbour(forward: true) != nil
    case .previousTab: neighbour(forward: false) != nil
    case .pinPage: pinnableFacts != nil
    case .reader: page.map { $0.isReaderAvailable || $0.isReaderShown } == true
    case .zoomIn: page?.canZoomIn == true
    case .zoomOut: page?.canZoomOut == true
    case .actualSize: page.map { $0.zoomPercent != 100 } == true
    case .settings, .showLibrary: isReady
    case .stop: page?.isLoading == true
    }
  }

  public func perform(_ command: BrowserKeyCommand) {
    guard isEnabled(command) else { return }
    switch command {
    case .newTab: openSearch(incognito: false)
    case .newIncognitoTab: openSearch(incognito: true)
    case .openLocation: openLocation()
    case .closeTab: if let id = closingID { deck.close(id) }
    case .reopenClosedTab: reopen()
    case .reload: app.pageCommands?.reload()
    case .find: app.pageCommands?.find()
    case .back: app.pageCommands?.goBack()
    case .forward: app.pageCommands?.goForward()
    case .showTab(let number): if let tab = tab(number: number) { deck.open(tab) }
    case .showAllTabs: toggleDeck()
    case .nextTab: if let tab = neighbour(forward: true) { app.selectTab(id: tab.id) }
    case .previousTab: if let tab = neighbour(forward: false) { app.selectTab(id: tab.id) }
    case .pinPage: pageMenu?.perform(.togglePin)
    case .reader: app.pageCommands?.toggleReader()
    case .zoomIn: app.pageCommands?.zoom(.zoomIn)
    case .zoomOut: app.pageCommands?.zoom(.zoomOut)
    case .actualSize: app.pageCommands?.zoom(.reset)
    case .settings: app.send(.present(.settings(page: nil)))
    case .stop: app.pageCommands?.stop()
    case .showLibrary(let section): app.send(.present(.library(section)))
    }
  }

  func neighbour(forward: Bool) -> DeckTab? {
    guard isReady, app.shell.surface == .browsing, let current = app.selectedTab?.id else { return nil }
    let tabs = shownTabs
    guard tabs.count > 1, let index = tabs.firstIndex(where: { $0.id == current }) else { return nil }
    let next = (index + (forward ? 1 : -1) + tabs.count) % tabs.count
    return tabs[next]
  }

  func tab(number: Int) -> DeckTab? {
    let tabs = shownTabs
    guard number >= 1 else { return nil }
    return number >= 9 ? tabs.last : tabs.indices.contains(number - 1) ? tabs[number - 1] : nil
  }

  private var plusAnchor: SearchAnchorID? {
    let anchor: SearchAnchorID =
      switch app.shell.surface {
      case .start: .startPlus
      case .browsing: .address
      case .deck: .deckPlus
      }
    return app.searchAnchors[anchor] == nil ? nil : anchor
  }

  private func openSearch(incognito: Bool) {
    app.isIncognito = incognito
    app.send(.openSearch(SearchSession(anchor: plusAnchor, incognito: incognito)))
  }

  private func openLocation() {
    guard app.shell.surface == .browsing, let tab = app.selectedTab, tab.hasPage else {
      openSearch(incognito: app.isIncognito)
      return
    }
    let anchor: SearchAnchorID? = app.searchAnchors[.address] == nil ? nil : .address
    app.send(.openSearch(SearchSession(anchor: anchor, query: tab.url, incognito: tab.isPrivate)))
  }

  private func reopen() {
    let before = Set(deck.source.snapshot.tabs.map(\.id))
    guard deck.source.perform(.reopenLastClosed) else { return }
    deck.refresh()
    guard let fresh = deck.source.snapshot.tabs.first(where: { !before.contains($0.id) }) else { return }
    app.isIncognito = false
    deck.open(fresh)
  }

  private func toggleDeck() {
    if app.shell.surface == .deck {
      app.send(.closeDeck(selectedHasPage: app.selectedTab?.hasPage == true))
    } else {
      app.send(.openDeck)
    }
  }
}
