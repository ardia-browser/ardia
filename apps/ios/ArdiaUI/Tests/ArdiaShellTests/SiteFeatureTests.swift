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

  func sharedTable<Table: Decodable>(_ name: String) throws -> Table {
    let root = (0..<6).reduce(URL(fileURLWithPath: #filePath)) { url, _ in url.deletingLastPathComponent() }
    return try JSONDecoder().decode(Table.self, from: Data(contentsOf: root.appending(path: "crates/browsing/tests/vectors/\(name).json")))
  }

  @Test func blockingIsOffOnlyForTheSiteItWasTurnedOffOn() throws {
    let rows: [[String: [String]]] = try sharedTable("site-coverage")
    #expect(rows.count > 8)
    for row in rows {
      let (off, on) = (try #require(row["off"]), try #require(row["on"]))
      for stored in try #require(row["stored"]) {
        for host in off { #expect(!SiteBlockers(host: host, trustedHosts: [stored]).enabled, "\(stored) \(host)") }
        for host in on { #expect(SiteBlockers(host: host, trustedHosts: [stored]).enabled, "\(stored) \(host)") }
        #expect(SiteBlockers.setting(true, for: off[0], in: [stored, "b.example"]) == ["b.example"])
      }
    }
  }

  @Test func aSiteCoversOnlyItselfWhenThePublicSuffixListCannotBeRead() throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "suffixes-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let whole = try String(contentsOf: try #require(PublicSuffixes.bundledList), encoding: .utf8)
    var withoutNewline = whole
    while withoutNewline.last?.isNewline == true { withoutNewline.removeLast() }
    let cutLastRule = String(withoutNewline.dropLast())
    #expect(cutLastRule.split(whereSeparator: \.isNewline).filter { !$0.hasPrefix("//") }.count == PublicSuffixes.ruleCount)
    let contents = [
      "empty": Data(),
      "cut": Data("com\nexample.com\n".utf8),
      "no-trailing-newline": Data(withoutNewline.utf8),
      "cut-last-rule": Data(cutLastRule.utf8),
      "garbled": Data([0x63, 0x6f, 0x6d, 0x0a, 0xff]),
    ]
    for (name, data) in contents { try data.write(to: folder.appending(path: name)) }
    let rows: [[String: [String]]] = try sharedTable("site-coverage")
    let lists: [URL?] = [nil] + (contents.keys + ["missing"]).map { folder.appending(path: $0) }
    for list in lists {
      var failures = 0
      let unread = PublicSuffixes(list: list) { _ in failures += 1 }
      #expect(failures == 1, "\(list?.lastPathComponent ?? "nil")")
      func blocks(_ host: String, _ stored: String) -> Bool { SiteBlockers(host: host, trustedHosts: [stored], suffixes: unread).enabled }
      for row in rows {
        for stored in try #require(row["stored"]) {
          #expect(!blocks(stored, stored), "\(stored)")
          for host in try #require(row["on"]) { #expect(blocks(host, stored), "\(stored) \(host)") }
        }
      }
      #expect(!blocks("www.example.com", "example.com"))
      #expect(blocks("news.example.com", "example.com"))
    }
  }

  @Test func theBundledPublicSuffixListIsReadWhole() {
    #expect(PublicSuffixes.shared.contains("co.uk"))
    #expect(!PublicSuffixes.shared.contains("example.com"))
  }

  @Test func namesSitesAsTheSharedCoreDoes() throws {
    let spellings: [String: String] = try sharedTable("site-spellings")
    #expect(spellings.count > 15)
    for (host, site) in spellings { #expect(SiteStore.normalize(host) == site, "\(host)") }
  }

  func grant(_ host: String, _ permissions: String = #""camera""#, at time: Int = 1) -> String {
    #"{"grantedAt":\#(time),"host":"\#(host)","origin":"https://\#(host)","permissions":[\#(permissions)]}"#
  }

  func seedGrants(_ entries: [String]) -> SiteStore {
    defaults.set(Data("[\(entries.joined(separator: ","))]".utf8), forKey: "browsing.sitePermissions")
    return SiteStore(defaults: defaults, now: { Date(timeIntervalSince1970: 2_000_000_000) })
  }

  func storedText(_ key: String = "browsing.sitePermissions") throws -> String {
    String(decoding: try #require(defaults.data(forKey: key)), as: UTF8.self)
  }

  func storedGrants() throws -> [Any] {
    try #require(try JSONSerialization.jsonObject(with: Data(storedText().utf8)) as? [Any])
  }

  func storedSites() throws -> NSDictionary {
    try #require(try JSONSerialization.jsonObject(with: Data(storedText("browsing.sites").utf8)) as? NSDictionary)
  }

  @Test func `an unreadable permission hides only itself and keeps its place through every edit`() throws {
    let future = grant("future.example", #""telepathy""#)
    let noOrigin = #"{"grantedAt":1,"host":"a.example","origin":"","permissions":["camera"]}"#
    let otherShape = #"{"grantedAt":1,"host":"b.example","origin":"https://b.example","permissions":[{"kind":"camera"}]}"#
    let store = seedGrants([future, grant("z.example"), noOrigin, "7", grant("a.example"), otherShape])
    #expect(store.grants.map(\.host) == ["a.example", "z.example"])
    #expect(store.allows([.camera], origin: "https://z.example"))
    store.allow([.location], origin: "https://z.example", host: "z.example")
    store.allow([.camera], origin: "https://new.example", host: "new.example")
    let hosts = try storedGrants().map { ($0 as? [String: Any])?["origin"] as? String ?? "\($0)" }
    #expect(hosts == ["https://future.example", "https://z.example", "", "7", "https://a.example", "https://b.example", "https://new.example"])
    #expect(SiteStore(defaults: defaults).grants == store.grants)
    for host in ["z.example", "a.example", "new.example"] { store.revoke(nil, host: host) }
    #expect(store.grants.isEmpty)
    #expect(try storedText() == "[\(future),\(noOrigin),7,\(otherShape)]")
  }

  @Test func `a permission this version does not know stays with its site until the site is revoked`() throws {
    let store = seedGrants([grant("a.example", #""telepathy""#), grant("b.example", #""camera","telepathy","location""#)])
    store.allow([.camera], origin: "https://a.example", host: "a.example")
    store.revoke(.camera, host: "b.example")
    let names = try storedGrants().map { ($0 as? [String: Any])?["permissions"] as? [String] }
    #expect(names == [["camera", "telepathy"], ["location", "telepathy"]])
    store.revoke(.camera, host: "a.example")
    store.revoke(nil, host: "b.example")
    #expect(try storedText() == "[]")
    let other = grant("other.example", #""telepathy""#)
    let split = seedGrants([grant("a.example", #""telepathy""#), other, grant("a.example", #""camera","location""#)])
    split.revoke(.camera, host: "a.example")
    #expect(try storedGrants().count == 3)
    split.revoke(.location, host: "a.example")
    #expect(try storedText() == "[\(other)]")
  }

  @Test func `permissions past the limit stay usable and can be revoked`() throws {
    let count = SiteStore.grantLimit + 2
    let store = seedGrants((0..<count).map { grant("s\($0).example", at: $0) } + [grant("s1.example", #""location""#)])
    #expect(store.grants.count == count)
    #expect(store.permissions(for: "s1.example") == [.camera])
    store.revoke(nil, host: "s\(count - 1).example")
    #expect(try storedGrants().count == count - 1)
    store.allow([.camera], origin: "https://new.example", host: "new.example")
    #expect(store.grants.count == count - 1)
    #expect(!store.grants.contains { $0.host == "s0.example" })
    #expect(SiteStore(defaults: defaults).grants == store.grants)
  }

  @Test(arguments: ["nope", "{broken", #"{"origin":"https://a.example"}"#, #""text""#])
  func `stored text of another shape is kept when a site changes`(raw: String) throws {
    defaults.set(Data(raw.utf8), forKey: "browsing.sitePermissions")
    defaults.set(Data("[\(raw)".utf8), forKey: "browsing.sites")
    let store = SiteStore(defaults: defaults)
    #expect(store.grants.isEmpty && store.sites.isEmpty)
    store.allow([.camera], origin: "https://a.example", host: "a.example")
    store.setNightShade(.always, for: "a.example", isPrivate: false)
    #expect(try storedGrants().first as? String == raw)
    #expect(try storedSites() == ["": "[\(raw)", "a.example": ["nightShade": "always"]])
    let reopened = SiteStore(defaults: defaults)
    #expect(reopened.grants.map(\.origin) == ["https://a.example"])
    #expect(reopened.sites == store.sites)
  }

  @Test func `unreadable site settings hide only themselves and survive changes to other settings`() throws {
    let raw = #"{"a.example":{"pageZoom":1.25,"nightShade":"dusk","readerFont":"serif"},"b.example":{"desktopSite":true,"readerFont":"mono"},"c.example":{"readerFont":"serif"},"d.example":["v2"],"e.example":42}"#
    defaults.set(Data(raw.utf8), forKey: "browsing.sites")
    let store = SiteStore(defaults: defaults)
    #expect(store.sites == ["a.example": SiteEntry(pageZoom: 1.25), "b.example": SiteEntry(desktopSite: true)])
    store.update("a.example", isPrivate: false) { $0 = SiteEntry(pageZoom: 1.5, desktopSite: true) }
    store.update("c.example", isPrivate: false) { $0.desktopSite = true }
    store.update("b.example", isPrivate: false) { $0 = SiteEntry() }
    #expect(
      try storedSites() == [
        "a.example": ["pageZoom": 1.5, "desktopSite": true, "nightShade": "dusk", "readerFont": "serif"], "b.example": ["readerFont": "mono"],
        "c.example": ["desktopSite": true, "readerFont": "serif"], "d.example": ["v2"], "e.example": 42,
      ])
    #expect(SiteStore(defaults: defaults).sites == store.sites)
  }

  @Test func `deleting a site removes everything stored for it and nothing else`() throws {
    let other = grant("b.example", #""telepathy""#)
    defaults.set(Data(#"{"a.example":{"pageZoom":1.25,"readerFont":"serif"},"www.a.example":["v2"],"b.example":["v2"]}"#.utf8), forKey: "browsing.sites")
    let store = seedGrants([grant("a.example"), grant("www.a.example", #""telepathy""#), other, "7"])
    store.delete("www.A.example")
    #expect(store.sites.isEmpty && store.grants.isEmpty)
    #expect(try storedSites() == ["b.example": ["v2"]])
    #expect(try storedText() == "[\(other),7]")
  }

  @Test func `site settings past the limit stay stored and a deleted site stays deleted under every spelling`() throws {
    let count = SiteStore.siteLimit + 2
    let sites = (0..<count).map { #""s\#($0).example":{"desktopSite":true}"# } + [#""www.s1.example":{"pageZoom":2}"#]
    defaults.set(Data("{\(sites.joined(separator: ","))}".utf8), forKey: "browsing.sites")
    let store = SiteStore(defaults: defaults)
    #expect(store.sites.count == count)
    store.delete("s1.example")
    #expect(try storedSites().count == count - 1)
    store.update("new.example", isPrivate: false) { $0.desktopSite = true }
    #expect(store.sites.count == count - 1)
    #expect(store.sites["s0.example"] == nil && store.sites["s1.example"] == nil)
    #expect(SiteStore(defaults: defaults).sites == store.sites)
  }
}
