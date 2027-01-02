import ArdiaDesign
import SwiftUI
import Testing
@testable import ArdiaWeb

@Suite struct BarSchemeTests {
  @Test func `matching the page takes the page tone over the app scheme`() {
    #expect(BarScheme.scheme(isPrivate: false, tone: .dark, matchesPage: true, app: .light) == .dark)
    #expect(BarScheme.scheme(isPrivate: false, tone: .light, matchesPage: true, app: .dark) == .light)
    #expect(BarScheme.scheme(isPrivate: false, tone: nil, matchesPage: true, app: .dark) == .dark)
  }

  @Test func `with Match Bar to Page off the bar follows the app scheme`() {
    #expect(BarScheme.scheme(isPrivate: false, tone: .dark, matchesPage: false, app: .light) == .light)
    #expect(BarScheme.scheme(isPrivate: false, tone: .light, matchesPage: false, app: .dark) == .dark)
  }

  @Test func `Incognito keeps the bar dark either way`() {
    #expect(BarScheme.scheme(isPrivate: true, tone: .light, matchesPage: true, app: .light) == .dark)
    #expect(BarScheme.scheme(isPrivate: true, tone: .light, matchesPage: false, app: .light) == .dark)
  }

  @Test func `the bar follows what is behind it, not the brand color the site declares`() {
    let white = RGB(red: 1, green: 1, blue: 1)
    let black = RGB(red: 0.067, green: 0.067, blue: 0.067)
    let page = PageState(tabID: "shop", isPrivate: false)
    page.themeColor = black
    #expect(page.barTone == .dark)
    page.backgroundColor = white
    #expect(page.barTone == .light)
    page.themeColor = white
    page.backgroundColor = black
    #expect(page.barTone == .dark)
  }
}
