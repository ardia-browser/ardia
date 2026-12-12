import Foundation
import Testing
@testable import ArdiaSettings

@Suite struct SettingsStorageTests {
  @Test func unsetKeysReadTheirDefaults() {
    let storage = InMemorySettingsStorage()
    #expect(storage.choice(.autoArchiveInterval, as: TabArchiveInterval.self) == .never)
    #expect(storage.choice(.nightShade, as: NightShadeMode.self) == .disabled)
    #expect(storage.choice(.schemeChoice, as: SchemeChoice.self) == .matchMac)
    #expect(storage.bool(.searchSuggestions))
    #expect(!storage.bool(.deckGrid))
    #expect(storage.number(.mediaSkipSeconds) == 15)
  }

  @Test func unknownStoredChoiceFallsBackToTheDefault() {
    let storage = InMemorySettingsStorage([.barTint: .text("rainbow"), .swipeNavigation: .number(3)])
    #expect(storage.choice(.barTint, as: BarTint.self) == BarTint.none)
    #expect(storage.choice(.swipeNavigation, as: SwipeNavigation.self) == .screenEdges)
  }

  @Test func writesUseTheCoreKeyNames() {
    let storage = InMemorySettingsStorage()
    storage.setChoice(.interfaceStyle, InterfaceStyle.classic)
    storage.setBool(.clearDataOnExit, true)
    #expect(storage.values[.interfaceStyle] == .text("classic"))
    #expect(storage.values[.clearDataOnExit] == .bool(true))
    #expect(SettingsKey.interfaceStyle.rawValue == "settings.interfaceStyle")
    #expect(SettingsKey.autoArchiveInterval.rawValue == "tabs.autoArchiveInterval")
  }

  @Test(arguments: [(0.0, ClarityChoice.frosted), (0.5, .frosted), (0.51, .clear), (1.0, .clear)])
  func clarityIsATwoWayChoice(stored: Double, expected: ClarityChoice) {
    #expect(ClarityChoice(stored: stored) == expected)
  }

  @Test func nonFiniteNumbersReadTheDefault() {
    let storage = InMemorySettingsStorage([.glassClarity: .number(.nan)])
    #expect(storage.number(.glassClarity) == 0.5)
  }
}

@Suite struct SettingsRoutesTests {
  @Test func rootRowsFollowOffers() {
    let all = SettingsRootRow.rows(SettingsOffers(experimental: true)).map(\.page)
    #expect(all == [.passwords, .general, .tabs, .notifications, .pictureInPicture, .appearance, .search, .siteSettings, .experimental])
    let bare = SettingsRootRow.rows(SettingsOffers(sync: false, pictureInPicture: false)).map(\.page)
    #expect(bare == [.general, .tabs, .notifications, .appearance, .search, .siteSettings])
    #expect(SettingsPage(name: "notifications") == .notifications)
    #expect(NotificationsState().kinds(SettingsOffers(sync: false)) == [.downloads])
    #expect(NotificationsState().kinds(SettingsOffers()) == [.downloads, .macTabs])
  }

  @Test func pageNamesRoundTrip() {
    #expect(SettingsPage(name: "siteSettings") == .siteSettings)
    #expect(SettingsPage(name: "syncWords") == .syncWords)
    #expect(SettingsPage(name: "nope") == nil)
  }
}
