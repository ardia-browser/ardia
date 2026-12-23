import ArdiaDesign
import Testing
@testable import ArdiaShell

@MainActor
struct NewTabSearchTests {
  private func browsing() -> AppModel {
    let model = AppModel(core: PreviewCoreServices(tabs: [CoreTab(id: "t1", url: "https://example.com/", title: "", isPrivate: false, lastActiveMs: 0)], selectedId: nil))
    model.selectTab(id: "t1")
    return model
  }

  @Test func `a new tab from a page keeps that page under search and grows from the bar plus`() {
    let model = browsing()
    model.openNewTabSearch(incognito: false)
    #expect(model.shell.surface == .browsing)
    #expect(model.selectedTab?.id == "t1")
    #expect(model.shell.search?.anchor == .barPlus)
  }

  @Test func `cancelling a new tab returns to the page and its privacy`() {
    let model = browsing()
    model.openNewTabSearch(incognito: true)
    #expect(model.isIncognito)
    model.send(.closeSearch)
    #expect(model.shell.surface == .browsing)
    #expect(model.selectedTab?.id == "t1")
    #expect(!model.isIncognito)
  }

  @Test func `a privacy choice made while a new tab search is open survives a dismissal`() {
    let normal = browsing()
    normal.openNewTabSearch(incognito: false)
    normal.isIncognito = true
    normal.send(.dismissAll)
    #expect(normal.isIncognito)
    let forgotten = browsing()
    forgotten.isIncognito = true
    forgotten.openNewTabSearch(incognito: true)
    forgotten.forgetSession()
    #expect(!forgotten.isIncognito)
  }

  @Test func `opening a result from a new tab search opens a second tab`() throws {
    let model = browsing()
    model.openNewTabSearch(incognito: false)
    let url = try #require(try? model.core.validateExternalUrl("https://ardia.dev/", source: .sync))
    #expect(model.openPage(url))
    model.send(.closeSearch)
    #expect(model.tabs.tabs.count == 2)
    #expect(model.selectedTab?.id != "t1")
  }

  @Test func `a new tab from the start page still opens on the start page`() {
    let model = AppModel(core: PreviewCoreServices(tabs: [], selectedId: nil))
    model.openNewTabSearch(incognito: false)
    #expect(model.shell.surface == .start)
    #expect(model.shell.search?.anchor == .startPlus)
  }
}
