import Testing
@testable import ArdiaDesign

@Suite struct BarPreferencesTests {
  @Test func `the bar follows the page and stays untinted by default`() {
    let preferences = BarPreferences()
    #expect(preferences.matchesPage)
    #expect(preferences.glassTint(for: SpaceLook(preset: .plum), incognito: false) == nil)
  }

  @Test func `a tinted bar takes the Space glass tint outside Incognito`() {
    let tinted = BarPreferences(tinted: true)
    let plum = SpaceLook(preset: .plum)
    #expect(tinted.glassTint(for: plum, incognito: false) == SpaceInk.glassTint(for: plum, incognito: false))
    #expect(tinted.glassTint(for: plum, incognito: false) != nil)
    #expect(tinted.glassTint(for: plum, incognito: true) == nil)
    #expect(tinted.glassTint(for: SpaceLook(preset: .neutral), incognito: false) == nil)
  }
}
