import ArdiaTestSupport
import Foundation
import Testing
@testable import ArdiaShell

@Suite("Search history queries")
struct SearchHistoryQueryTests {
  @Test(arguments: [
    ("https://www.google.com/search?q=sintra+palace", "sintra palace"),
    ("https://duckduckgo.com/?q=caf%C3%A9&ia=web", "café"),
    ("https://www.bing.com/search?form=x&q=tides", "tides"),
    ("https://www.youtube.com/results?search_query=x", nil),
    ("https://example.com/?q=hidden", nil),
    ("ftp://google.com/?q=x", nil),
    ("https://google.com/search?q=+++", nil),
    ("https://evilgoogle.com/?q=x", nil),
  ] as [(String, String?)])
  func extractsQueries(url: String, query: String?) {
    #expect(SearchHistoryQuery.query(in: url) == query)
  }

  @Test func recentSearchesAreNewestFirstUniqueAndCapped() {
    let visits = [
      SearchHistoryVisit(url: "https://google.com/search?q=one", lastVisitMs: 1),
      SearchHistoryVisit(url: "https://google.com/search?q=two", lastVisitMs: 5),
      SearchHistoryVisit(url: "https://bing.com/search?q=Two", lastVisitMs: 4),
      SearchHistoryVisit(url: "https://example.com/", lastVisitMs: 9),
      SearchHistoryVisit(url: "https://google.com/search?q=three", lastVisitMs: 3),
      SearchHistoryVisit(url: "https://google.com/search?q=four", lastVisitMs: 2),
    ]
    #expect(SearchHistoryQuery.recent(visits) == ["two", "three", "four"])
    #expect(SearchHistoryQuery.urls(matching: "TWO", in: visits) == ["https://google.com/search?q=two", "https://bing.com/search?q=Two"])
  }

  @Test func longQueriesAreCapped() {
    let long = String(repeating: "a", count: 2000)
    #expect(SearchHistoryQuery.query(in: "https://google.com/search?q=\(long)")?.count == SearchHistoryQuery.longestQuery)
  }
}

@Suite("Page translation")
struct PageTranslationTests {
  @Test func buildsGoogleTranslateAddress() throws {
    let page = try #require(URL(string: "https://example.pt/a?b=1&c=2"))
    let url = try #require(PageTranslation.url(translating: page, into: "en"))
    let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
    #expect(url.host() == "translate.google.com")
    #expect(items.first { $0.name == "u" }?.value == "https://example.pt/a?b=1&c=2")
    #expect(items.first { $0.name == "tl" }?.value == "en")
  }

  @Test func refusesNonWebPagesAndBadLanguages() throws {
    #expect(PageTranslation.url(translating: try #require(URL(string: "file:///etc/hosts")), into: "en") == nil)
    #expect(PageTranslation.url(translating: try #require(URL(string: "https://a.example")), into: "en\"><") == nil)
    #expect(PageTranslation.url(translating: try #require(URL(string: "https://a.example")), into: "auto") == nil)
  }

  @Test func remembersTheLanguageChosenOnGoogle() throws {
    #expect(PageTranslation.chosenLanguage(in: try #require(URL(string: "https://example-pt.translate.goog/?_x_tr_sl=auto&_x_tr_tl=fr"))) == "fr")
    #expect(PageTranslation.chosenLanguage(in: try #require(URL(string: "https://translate.google.com/translate?tl=de&u=x"))) == "de")
    #expect(PageTranslation.chosenLanguage(in: try #require(URL(string: "https://example.com/?tl=de"))) == nil)
  }

  @Test func asksInPrivateTabsAndUntilConfirmed() {
    #expect(PageTranslation.asks(isPrivate: true, confirmed: true))
    #expect(PageTranslation.asks(isPrivate: false, confirmed: false))
    #expect(!PageTranslation.asks(isPrivate: false, confirmed: true))
  }

  @Test func systemLanguageHandlesChineseScripts() {
    #expect(PageTranslation.systemLanguage(preferred: ["zh-Hant-TW"]) == "zh-TW")
    #expect(PageTranslation.systemLanguage(preferred: ["zh-Hans-CN"]) == "zh-CN")
    #expect(PageTranslation.systemLanguage(preferred: ["pt-PT"]) == "pt")
    #expect(PageTranslation.systemLanguage(preferred: []) == "en")
  }
}

@Suite("Site store")
struct SiteStoreTests {
  let defaults: UserDefaults

  init() throws {
    defaults = ScratchDefaults()
  }

  @Test func nightShadeOverridesPersistPerNormalizedHost() {
    let store = SiteStore(defaults: defaults)
    store.setNightShade(.always, for: "WWW.Example.com.", isPrivate: false)
    #expect(store.nightShade(for: "example.com", isPrivate: false, default: .disabled) == .always)
    #expect(store.nightShade(for: "other.com", isPrivate: false, default: .automatic) == .automatic)
    let reopened = SiteStore(defaults: defaults)
    #expect(reopened.nightShade(for: "www.example.com", isPrivate: false, default: .disabled) == .always)
  }

  @Test func desktopModeFollowsTheDestinationAndPrivateOverridesExpire() {
    let store = SiteStore(defaults: defaults)
    store.update("www.example.com", isPrivate: false) { $0.desktopSite = true }
    store.update("example.com", isPrivate: true) { $0.desktopSite = nil }
    store.update("private.test", isPrivate: true) { $0.desktopSite = true }
    #expect(store.entry(for: "example.com", isPrivate: true).desktopSite == nil)
    #expect(store.entry(for: "other.test", isPrivate: false).desktopSite == nil)
    #expect(SiteStore(defaults: defaults).sites == ["example.com": SiteEntry(desktopSite: true)])
    store.endPrivateBrowsing()
    #expect(store.entry(for: "example.com", isPrivate: true).desktopSite == true)
    #expect(store.entry(for: "private.test", isPrivate: true).desktopSite == nil)
  }

  @Test func privateOverridesStayInMemory() {
    let store = SiteStore(defaults: defaults)
    store.setNightShade(.always, for: "example.com", isPrivate: true)
    #expect(store.nightShade(for: "example.com", isPrivate: true, default: .disabled) == .always)
    #expect(store.nightShade(for: "example.com", isPrivate: false, default: .disabled) == .disabled)
    #expect(SiteStore(defaults: defaults).sites.isEmpty)
    store.endPrivateBrowsing()
    #expect(store.nightShade(for: "example.com", isPrivate: true, default: .disabled) == .disabled)
  }

  @Test func keepsOtherSiteFieldsFromTheExpoApp() throws {
    let legacy = #"{"example.com":{"pageZoom":1.25,"nightShade":"weird"},"zoom.example":{"pageZoom":2}}"#
    defaults.set(Data(legacy.utf8), forKey: "browsing.sites")
    let store = SiteStore(defaults: defaults)
    #expect(store.entry(for: "example.com", isPrivate: false).pageZoom == 1.25)
    #expect(store.entry(for: "example.com", isPrivate: false).nightShade == nil)
    store.setNightShade(.disabled, for: "example.com", isPrivate: false)
    #expect(SiteStore(defaults: defaults).entry(for: "example.com", isPrivate: false) == SiteEntry(pageZoom: 1.25, nightShade: .disabled))
  }

  @Test func readsAndRevokesExpoPermissionGrants() throws {
    let legacy = #"[{"origin":"https://meet.google.com","host":"meet.google.com","permissions":["camera","microphone","telepathy"],"grantedAt":10},{"origin":"https://maps.apple.com","host":"maps.apple.com","permissions":["location"],"grantedAt":5}]"#
    defaults.set(Data(legacy.utf8), forKey: "browsing.sitePermissions")
    let store = SiteStore(defaults: defaults)
    #expect(store.grants.map(\.host) == ["maps.apple.com", "meet.google.com"])
    #expect(store.permissions(for: "meet.google.com") == [.camera, .microphone])
    store.revoke(.camera, host: "meet.google.com")
    #expect(store.permissions(for: "meet.google.com") == [.microphone])
    store.revoke(nil, host: "maps.apple.com")
    let reopened = SiteStore(defaults: defaults)
    #expect(reopened.grants.map(\.host) == ["meet.google.com"])
    #expect(reopened.allows([.microphone], origin: "https://meet.google.com"))
    #expect(!reopened.allows([.camera], origin: "https://meet.google.com"))
  }

  @Test func grantsAreCappedDroppingTheOldest() {
    var clock = Date(timeIntervalSince1970: 0)
    let store = SiteStore(defaults: defaults, now: { clock })
    for index in 0...SiteStore.grantLimit {
      clock = Date(timeIntervalSince1970: Double(index))
      store.allow([.location], origin: "https://s\(index).example", host: "s\(index).example")
    }
    #expect(store.grants.count == SiteStore.grantLimit)
    #expect(!store.grants.contains { $0.host == "s0.example" })
  }

  @Test(arguments: [("https", "a.example", 443, "https://a.example"), ("http", "A.example", 8080, "http://a.example:8080"), ("https", "a.example", nil, "https://a.example")] as [(String, String, Int?, String)])
  func originsDropDefaultPorts(scheme: String, host: String, port: Int?, origin: String) {
    #expect(SiteStore.origin(scheme: scheme, host: host, port: port) == origin)
  }

  @Test func refusesHostsThatAreNotHosts() {
    #expect(SiteStore.normalize("a/b") == "")
    #expect(SiteStore.normalize(String(repeating: "a", count: 300)) == "")
    #expect(SiteStore.normalize(" www.Example.org. ") == "example.org")
  }

  @Test func unreadablePermissionEntryHidesOnlyItselfAndSurvivesAllowAndRevoke() throws {
    let futureOnly = #"{"grantedAt":1,"host":"future.example","origin":"https://future.example","permissions":["telepathy"]}"#
    let badOrigin = #"{"grantedAt":1,"host":"empty.example","origin":"","permissions":["camera"]}"#
    let badType = #"{"grantedAt":"soon","host":"bad.example","origin":"https://bad.example","permissions":["camera"]}"#
    let valid = #"{"grantedAt":10,"host":"meet.google.com","origin":"https://meet.google.com","permissions":["camera"]}"#
    defaults.set(Data("[\(futureOnly),\(valid),\(badOrigin),7,\(badType)]".utf8), forKey: "browsing.sitePermissions")
    let store = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 20) })
    #expect(store.grants.map(\.host) == ["meet.google.com"])
    #expect(store.allows([.camera], origin: "https://meet.google.com"))
    store.allow([.location], origin: "https://maps.example", host: "maps.example")
    #expect(store.grants.map(\.host) == ["maps.example", "meet.google.com"])
    store.revoke(nil, host: "meet.google.com")
    store.revoke(nil, host: "maps.example")
    #expect(store.grants.isEmpty)
    let saved = String(decoding: try #require(defaults.data(forKey: "browsing.sitePermissions")), as: UTF8.self)
    #expect(saved == "[\(futureOnly),\(badOrigin),7,\(badType)]")
  }

  @Test func mixedKnownAndUnknownPermissionsSurviveAllowAndRevoke() throws {
    let mixed = #"{"grantedAt":10,"host":"meet.google.com","origin":"https://meet.google.com","permissions":["camera","telepathy"]}"#
    defaults.set(Data("[\(mixed)]".utf8), forKey: "browsing.sitePermissions")
    let store = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 20) })
    #expect(store.permissions(for: "meet.google.com") == [.camera])
    store.allow([.microphone], origin: "https://meet.google.com", host: "meet.google.com")
    let allowData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
    let afterAllow = try #require(try JSONSerialization.jsonObject(with: allowData) as? [[String: Any]])
    #expect((afterAllow.first?["permissions"] as? [String]) == ["camera", "microphone", "telepathy"])
    store.revoke(.camera, host: "meet.google.com")
    store.revoke(.microphone, host: "meet.google.com")
    #expect(store.grants.isEmpty)
    let revokeData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
    let afterRevoke = try #require(try JSONSerialization.jsonObject(with: revokeData) as? [[String: Any]])
    #expect(afterRevoke.count == 1)
    #expect((afterRevoke.first?["origin"] as? String) == "https://meet.google.com")
    #expect((afterRevoke.first?["permissions"] as? [String]) == ["telepathy"])
    #expect(SiteStore(defaults: defaults).grants.isEmpty)
  }

  @Test func allowingOnFutureOnlyOriginMergesIntoSingleEntry() throws {
    let mixed = #"{"grantedAt":10,"host":"meet.example","origin":"https://meet.example","permissions":["camera","telepathy"]}"#
    defaults.set(Data("[\(mixed)]".utf8), forKey: "browsing.sitePermissions")
    let store = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 20) })
    store.revoke(nil, host: "meet.example")
    #expect(store.grants.isEmpty)
    store.allow([.camera], origin: "https://meet.example", host: "meet.example")
    let afterReallowData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
    let afterReallow = try #require(try JSONSerialization.jsonObject(with: afterReallowData) as? [[String: Any]])
    #expect(afterReallow.count == 1)
    #expect((afterReallow.first?["origin"] as? String) == "https://meet.example")
    #expect((afterReallow.first?["permissions"] as? [String]) == ["camera", "telepathy"])

    let loadedFuture = #"{"grantedAt":1,"host":"meet.example","origin":"https://meet.example","permissions":["telepathy"]}"#
    let otherFuture = #"{"grantedAt":1,"host":"other.example","origin":"https://other.example","permissions":["telepathy"]}"#
    defaults.set(Data("[\(loadedFuture),\(otherFuture)]".utf8), forKey: "browsing.sitePermissions")
    let reloaded = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 30) })
    #expect(reloaded.grants.isEmpty)
    reloaded.allow([.camera], origin: "https://meet.example", host: "meet.example")
    let reloadedData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
    let reloadedList = try #require(try JSONSerialization.jsonObject(with: reloadedData) as? [[String: Any]])
    let meetEntries = reloadedList.filter { ($0["origin"] as? String) == "https://meet.example" }
    #expect(meetEntries.count == 1)
    #expect((meetEntries.first?["permissions"] as? [String]) == ["camera", "telepathy"])
    let savedText = String(decoding: reloadedData, as: UTF8.self)
    #expect(savedText.contains(otherFuture))
  }

  @Test func unreadableSiteSettingsHideOnlyThemselvesAndSurviveUpdates() throws {
    let raw = #"{"example.com":{"pageZoom":1.25},"future.example":42,"onlyfuture.example":{"readerFont":"serif"},"v2.example":["v2"]}"#
    defaults.set(Data(raw.utf8), forKey: "browsing.sites")
    let store = SiteStore(defaults: defaults)
    #expect(store.sites == ["example.com": SiteEntry(pageZoom: 1.25)])
    store.update("other.example", isPrivate: false) { $0.desktopSite = true }
    store.update("example.com", isPrivate: false) { $0.pageZoom = nil }
    store.update("other.example", isPrivate: false) { $0.desktopSite = nil }
    #expect(store.sites.isEmpty)
    let savedData = try #require(defaults.data(forKey: "browsing.sites"))
    let saved = try #require(try JSONSerialization.jsonObject(with: savedData) as? [String: Any])
    #expect(saved["future.example"] as? Int == 42)
    #expect(saved["v2.example"] as? [String] == ["v2"])
    #expect((saved["onlyfuture.example"] as? [String: String]) == ["readerFont": "serif"])
    #expect(saved["example.com"] == nil)
    #expect(saved["other.example"] == nil)
  }

  @Test func overflowAndCorruptTopLevelStorageAreHandledCleanly() throws {
    for corrupt in ["nope", "{broken", "[1,2]", "42"] {
      defaults.set(Data(corrupt.utf8), forKey: "browsing.sites")
      let store = SiteStore(defaults: defaults)
      #expect(store.sites.isEmpty)
      store.setNightShade(.always, for: "example.com", isPrivate: false)
      #expect(SiteStore(defaults: defaults).nightShade(for: "example.com", isPrivate: false, default: .disabled) == .always)
    }

    for raw in ["nope", "{broken", #"{"origin":"https://a.example"}"#] {
      defaults.set(Data(raw.utf8), forKey: "browsing.sitePermissions")
      let store = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 1) })
      #expect(store.grants.isEmpty)
      store.allow([.camera], origin: "https://a.example", host: "a.example")
      let rawData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
      let list = try #require(try JSONSerialization.jsonObject(with: rawData) as? [Any])
      #expect(list.first as? String == raw)
      #expect(SiteStore(defaults: defaults).grants.map(\.origin) == ["https://a.example"])
    }

    let extraGrants = (0..<(SiteStore.grantLimit + 2)).map { index in
      #"{"grantedAt":\#(index),"host":"s\#(index).example","origin":"https://s\#(index).example","permissions":["location"]}"#
    }
    defaults.set(Data("[\(extraGrants.joined(separator: ","))]".utf8), forKey: "browsing.sitePermissions")
    let grantStore = SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 999) })
    #expect(grantStore.grants.count == SiteStore.grantLimit)
    grantStore.revoke(nil, host: "s0.example")
    #expect(grantStore.grants.count == SiteStore.grantLimit)
    #expect(grantStore.grants.contains { $0.host == "s200.example" })
    let grantsData = try #require(defaults.data(forKey: "browsing.sitePermissions"))
    let storedGrants = try #require(try JSONSerialization.jsonObject(with: grantsData) as? [Any])
    #expect(storedGrants.count == SiteStore.grantLimit + 1)

    let extraSites = (0..<(SiteStore.siteLimit + 2)).map { index in
      #""s\#(String(format: "%03d", index)).example":{"desktopSite":true}"#
    }
    defaults.set(Data("{\(extraSites.joined(separator: ","))}".utf8), forKey: "browsing.sites")
    let siteStore = SiteStore(defaults: defaults)
    #expect(siteStore.sites.count == SiteStore.siteLimit)
    siteStore.update("s000.example", isPrivate: false) { $0.pageZoom = 1.5 }
    let sitesData = try #require(defaults.data(forKey: "browsing.sites"))
    let storedSites = try #require(try JSONSerialization.jsonObject(with: sitesData) as? [String: Any])
    #expect(storedSites.count == SiteStore.siteLimit + 2)
    #expect(storedSites["s501.example"] != nil)
  }
}
