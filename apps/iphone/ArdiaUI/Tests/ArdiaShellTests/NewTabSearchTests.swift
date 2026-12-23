import ArdiaDesign
import Testing
@testable import ArdiaShell

struct NewTabSearchTests {
  private func browsing() -> AppModel {
    let model = AppModel(core: PreviewCoreServices(tabs: [CoreTab(id: "t1", url: "https://example.com/", title: "", isPrivate: false, lastActiveMs: 0)], selectedId: nil))
    model.selectTab(id: "t1")
    return model
  }

  private func newTab(incognito: Bool) -> SearchSession {
    SearchSession(anchor: .barPlus, incognito: incognito)
  }

  @Test func `a new tab search asked for again while it folds away still gives the page's privacy back`() {
    let model = browsing()
    model.openSearch(newTab(incognito: true))
    let folding = model.beginSearchClose()
    model.openSearch(newTab(incognito: true))
    model.finishSearchClose(folding)
    #expect(model.shell.search == newTab(incognito: true))
    #expect(model.isIncognito)
    model.finishSearchClose(model.beginSearchClose())
    #expect(model.shell.search == nil)
    #expect(!model.isIncognito)
  }

  @Test func `a privacy choice made while a new tab search is open survives a dismissal`() {
    let normal = browsing()
    normal.openSearch(newTab(incognito: false))
    normal.isIncognito = true
    normal.send(.dismissAll)
    #expect(normal.isIncognito)
    let forgotten = browsing()
    forgotten.isIncognito = true
    forgotten.openSearch(newTab(incognito: true))
    forgotten.forgetSession()
    #expect(!forgotten.isIncognito)
  }

  @Test func `opening a result from a new tab search opens a second tab`() throws {
    let model = browsing()
    model.openSearch(newTab(incognito: false))
    let url = try #require(try? model.core.validateExternalUrl("https://ardia.dev/", source: .sync))
    #expect(model.openPage(url))
    model.send(.closeSearch)
    #expect(model.tabs.tabs.count == 2)
    #expect(model.selectedTab?.id != "t1")
  }
}
