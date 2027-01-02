import ArdiaDesign
import ArdiaTestSupport
import Foundation
import Testing
@testable import ArdiaShell

func freshDefaults() throws -> UserDefaults {
  ScratchDefaults()
}

struct AirTrafficMatcherTests {
  let matcher = SimpleAirTrafficMatcher()

  func rule(_ id: String, _ condition: AirTrafficCondition, enabled: Bool = true) -> AirTrafficRule {
    AirTrafficRule(id: id, enabled: enabled, condition: condition, target: .incognito)
  }

  @Test func `site rules take subdomains but not lookalikes`() {
    let rules = [rule("gh", .site(host: "github.com"))]
    #expect(matcher.firstMatch(in: rules, href: "https://github.com/a") == "gh")
    #expect(matcher.firstMatch(in: rules, href: "https://gist.github.com/a") == "gh")
    #expect(matcher.firstMatch(in: rules, href: "https://notgithub.com/a") == nil)
    #expect(matcher.firstMatch(in: rules, href: "https://github.com.evil.example/a") == nil)
  }

  @Test func `contains, equals and patterns match the whole link`() {
    #expect(matcher.firstMatch(in: [rule("c", .contains(text: "Docs"))], href: "https://example.com/docs/a") == "c")
    #expect(matcher.firstMatch(in: [rule("e", .equals(text: "example.com/docs"))], href: "https://www.example.com/docs/?q=1") == "e")
    #expect(matcher.firstMatch(in: [rule("e", .equals(text: "example.com/docs"))], href: "https://example.com/docs/more") == nil)
    #expect(matcher.firstMatch(in: [rule("p", .pattern(pattern: "*://*.figma.com/*"))], href: "https://www.figma.com/file/1") == "p")
    #expect(matcher.firstMatch(in: [rule("p", .pattern(pattern: "*://*.figma.com/*"))], href: "https://figma.org/") == nil)
  }

  @Test func `the first enabled valid rule wins`() {
    let rules = [
      rule("off", .anyLink, enabled: false),
      rule("broken", .site(host: "")),
      rule("site", .site(host: "example.com")),
      rule("any", .anyLink),
    ]
    #expect(matcher.firstMatch(in: rules, href: "https://example.com") == "site")
    #expect(matcher.firstMatch(in: rules, href: "https://other.org") == "any")
  }

  @Test func `only web links are routed`() {
    let rules = [rule("any", .anyLink)]
    #expect(matcher.firstMatch(in: rules, href: "mailto:a@b.c") == nil)
    #expect(matcher.firstMatch(in: rules, href: "javascript:alert(1)") == nil)
    #expect(matcher.firstMatch(in: rules, href: "not a link") == nil)
  }

  @Test func `problems explain what to fix`() {
    #expect(matcher.problem(with: .anyLink) == nil)
    #expect(matcher.problem(with: .site(host: "example.com")) == nil)
    #expect(matcher.problem(with: .site(host: "Example.com")) != nil)
    #expect(matcher.problem(with: .site(host: "https://example.com")) != nil)
    #expect(matcher.problem(with: .contains(text: "/")) != nil)
    #expect(matcher.problem(with: .pattern(pattern: " ")) != nil)
    #expect(matcher.problem(with: .equals(text: String(repeating: "a", count: 3000))) != nil)
  }

  @Test func `conditions round trip through kind and text`() {
    for condition: AirTrafficCondition in [.anyLink, .site(host: "a.com"), .pattern(pattern: "*://a.com/*"), .contains(text: "x"), .equals(text: "a.com/b")] {
      #expect(AirTrafficCondition(kind: condition.kind, text: condition.text) == condition)
    }
    #expect(AirTrafficCondition.Kind.allCases.filter(\.takesText).count == 4)
  }
}

struct AirTrafficStoreTests {
  @Test func `rules persist and reload in order`() throws {
    let defaults = try freshDefaults()
    let store = AirTrafficStore(defaults: defaults)
    #expect(store.add(AirTrafficRule(id: "a", condition: .site(host: "a.com"), target: .incognito)))
    #expect(store.add(AirTrafficRule(id: "b", condition: .contains(text: "news"), target: .space(id: "work"))))
    #expect(!store.add(AirTrafficRule(id: "a", condition: .anyLink, target: .incognito)))
    store.setEnabled(id: "a", false)
    store.update(AirTrafficRule(id: "b", condition: .contains(text: "sport"), target: .space(id: "home")))
    let reloaded = AirTrafficStore(defaults: defaults)
    #expect(reloaded.rules.map(\.id) == ["a", "b"])
    #expect(reloaded.rules.first?.enabled == false)
    #expect(reloaded.rules.last?.condition == .contains(text: "sport"))
    #expect(reloaded.rules.last?.target == .space(id: "home"))
  }

  @Test func `reordering follows list move semantics`() throws {
    let store = AirTrafficStore(defaults: try freshDefaults())
    for id in ["a", "b", "c", "d"] { store.add(AirTrafficRule(id: id, condition: .anyLink, target: .incognito)) }
    store.move(fromOffsets: IndexSet(integer: 0), toOffset: 3)
    #expect(store.rules.map(\.id) == ["b", "c", "a", "d"])
    store.move(fromOffsets: IndexSet(integer: 3), toOffset: 0)
    #expect(store.rules.map(\.id) == ["d", "b", "c", "a"])
    store.move(fromOffsets: IndexSet([0, 1]), toOffset: 4)
    #expect(store.rules.map(\.id) == ["c", "a", "d", "b"])
    store.remove(atOffsets: IndexSet(integer: 0))
    #expect(store.rules.map(\.id) == ["a", "d", "b"])
    store.remove(ids: ["d", "missing"])
    #expect(store.rules.map(\.id) == ["a", "b"])
  }

  @Test func `the store holds at most one hundred rules`() throws {
    let store = AirTrafficStore(defaults: try freshDefaults())
    for index in 0..<AirTrafficStore.mostRules { #expect(store.add(AirTrafficRule(id: "r\(index)", condition: .anyLink, target: .incognito))) }
    #expect(!store.canAdd)
    #expect(!store.add(AirTrafficRule(id: "extra", condition: .anyLink, target: .incognito)))
    #expect(store.rules.count == 100)
  }

  @Test func `damaged storage starts empty`() throws {
    for raw in ["nope", "{broken", "\"not-an-array\"", "{\"id\":\"a\"}"] {
      let defaults = try freshDefaults()
      defaults.set(Data(raw.utf8), forKey: AirTrafficStore.defaultsKey)
      #expect(AirTrafficStore(defaults: defaults).rules.isEmpty)
    }
  }

  @Test func `unreadable rules do not hide readable ones and survive edits`() throws {
    let defaults = try freshDefaults()
    let first = AirTrafficRule(id: "first", condition: .site(host: "github.com"), target: .space(id: "work"))
    let second = AirTrafficRule(id: "second", condition: .contains(text: "bank"), target: .incognito)
    let firstRaw = try JSONDecoder().decode(RawJSON.self, from: JSONEncoder().encode(first))
    let secondRaw = try JSONDecoder().decode(RawJSON.self, from: JSONEncoder().encode(second))
    let future: RawJSON = .object([
      "id": .string("future"),
      "enabled": .bool(true),
      "condition": .object(["header": .object(["name": .string("X-Team"), "caseSensitive": .bool(false)])]),
      "target": .object(["window": .object(["index": .int(2), "ratio": .double(1.5), "tags": .array([.string("a"), .null])])]),
    ])
    let encoded = try JSONEncoder().encode([firstRaw, future, secondRaw])
    defaults.set(encoded, forKey: AirTrafficStore.defaultsKey)

    let store = AirTrafficStore(defaults: defaults)
    #expect(store.rules == [first, second])
    #expect(store.target(for: "https://github.com/ardia") == .space(id: "work"))
    #expect(store.target(for: "https://mybank.example/login") == .incognito)

    #expect(store.add(AirTrafficRule(id: "third", condition: .anyLink, target: .incognito)))
    #expect(store.update(AirTrafficRule(id: "first", condition: .site(host: "gitlab.com"), target: .space(id: "work"))))
    store.setEnabled(id: "second", false)
    store.move(fromOffsets: IndexSet(integer: 2), toOffset: 0)
    store.remove(ids: ["second"])

    let savedData = try #require(defaults.data(forKey: AirTrafficStore.defaultsKey))
    let savedValues = try JSONDecoder().decode([RawJSON].self, from: savedData)
    #expect(savedValues.contains(future))

    let reloaded = AirTrafficStore(defaults: defaults)
    #expect(reloaded.rules.map(\.id) == ["third", "first"])
    #expect(reloaded.target(for: "https://gitlab.com/a") == .incognito)

    reloaded.remove(ids: ["third", "first"])
    #expect(reloaded.rules.isEmpty)
    let clearedData = try #require(defaults.data(forKey: AirTrafficStore.defaultsKey))
    let clearedValues = try JSONDecoder().decode([RawJSON].self, from: clearedData)
    #expect(clearedValues == [future])
  }

  @Test func `non object elements and overflow rules are kept while duplicate ids are dropped`() throws {
    let defaults = try freshDefaults()
    var rawEntries: [RawJSON] = [.null, .int(42), .string("bad")]
    for index in 0..<(AirTrafficStore.mostRules + 2) {
      let rule = AirTrafficRule(id: "r\(index)", condition: .site(host: "s\(index).example"), target: .incognito)
      rawEntries.append(try JSONDecoder().decode(RawJSON.self, from: JSONEncoder().encode(rule)))
    }
    let duplicate = AirTrafficRule(id: "r0", condition: .anyLink, target: .space(id: "dup"))
    rawEntries.append(try JSONDecoder().decode(RawJSON.self, from: JSONEncoder().encode(duplicate)))
    defaults.set(try JSONEncoder().encode(rawEntries), forKey: AirTrafficStore.defaultsKey)

    let store = AirTrafficStore(defaults: defaults)
    #expect(store.rules.count == AirTrafficStore.mostRules)
    #expect(!store.canAdd)
    #expect(store.rules.first?.id == "r0")
    #expect(store.rules.first?.target == .incognito)

    store.remove(ids: ["r0"])
    let savedData = try #require(defaults.data(forKey: AirTrafficStore.defaultsKey))
    let savedValues = try JSONDecoder().decode([RawJSON].self, from: savedData)
    #expect(savedValues.contains(.null))
    #expect(savedValues.contains(.int(42)))
    #expect(savedValues.contains(.string("bad")))
    #expect(savedValues.count == AirTrafficStore.mostRules - 1 + 3 + 2)

    let reloaded = AirTrafficStore(defaults: defaults)
    #expect(reloaded.rules.count == AirTrafficStore.mostRules)
    #expect(reloaded.rules.last?.id == "r100")
  }

  @Test func `the target comes from the first matching rule`() throws {
    let store = AirTrafficStore(defaults: try freshDefaults())
    store.add(AirTrafficRule(id: "bank", condition: .site(host: "bank.example"), target: .incognito))
    store.add(AirTrafficRule(id: "work", condition: .contains(text: "jira"), target: .space(id: "work")))
    #expect(store.target(for: "https://login.bank.example/") == .incognito)
    #expect(store.target(for: "https://acme.atlassian.net/jira/1") == .space(id: "work"))
    #expect(store.target(for: "https://example.com") == nil)
  }
}

struct AirTrafficRoutingTests {
  func routedModel(rules: [AirTrafficRule]) throws -> (AppModel, AirTrafficStore) {
    let model = AppModel(core: PreviewCoreServices.demo(), signer: SignedWith(key: "secret"), toastClock: ManualClock())
    let store = AirTrafficStore(defaults: try freshDefaults())
    for rule in rules { store.add(rule) }
    model.airTraffic = store
    return (model, store)
  }

  @Test func `an incognito rule opens the link in an incognito tab`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(condition: .site(host: "bank.example"), target: .incognito)])
    model.receive(url: try #require(URL(string: "https://bank.example/login")))
    #expect(model.shell.surface == .browsing)
    #expect(model.selectedTab?.url == "https://bank.example/login")
    #expect(model.selectedTab?.isPrivate == true)
    #expect(model.isIncognito)
  }

  @Test func `a space rule moves the new tab into its space`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(condition: .site(host: "github.com"), target: .space(id: "work"))])
    var moves: [String] = []
    model.moveTabToSpace = { tab, space in
      moves.append(tab + "|" + space)
      return true
    }
    model.receive(url: try #require(URL(string: "https://gist.github.com/a")))
    let selected = try #require(model.tabs.selectedId)
    #expect(moves == [selected + "|work"])
    #expect(model.selectedTab?.isPrivate == false)
    #expect(!model.isIncognito)
    #expect(model.toasts.current == nil)
  }

  @Test func `a missing space keeps the tab here and says so`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(condition: .site(host: "github.com"), target: .space(id: "gone"))])
    model.moveTabToSpace = { _, _ in false }
    model.receive(url: try #require(URL(string: "https://github.com/a")))
    #expect(model.shell.surface == .browsing)
    #expect(model.selectedTab?.url == "https://github.com/a")
    #expect(model.selectedTab?.isPrivate == false)
    #expect(model.toasts.current?.key == "space-unavailable")
    #expect(model.toasts.current?.tone == .warning)
  }

  @Test func `a failed incognito open keeps the current mode`() async throws {
    let core = PreviewCoreServices.demo()
    let model = AppModel(core: core, toastClock: ManualClock())
    let store = AirTrafficStore(defaults: try freshDefaults())
    store.add(AirTrafficRule(condition: .site(host: "bank.example"), target: .incognito))
    model.airTraffic = store
    let url = try core.validateExternalUrl("https://bank.example/login", source: .typed)
    await core.close()
    #expect(model.openRouted(url) == .incognito)
    #expect(!model.isIncognito)
    #expect(model.selectedTab?.isPrivate != true)
  }

  @Test func `a failed normal open leaves incognito on`() async throws {
    let core = PreviewCoreServices.demo()
    let model = AppModel(core: core, toastClock: ManualClock())
    model.airTraffic = AirTrafficStore(defaults: try freshDefaults())
    model.isIncognito = true
    let url = try core.validateExternalUrl("https://example.com/", source: .typed)
    await core.close()
    #expect(model.openRouted(url) == nil)
    #expect(model.isIncognito)
  }

  @Test func `links no rule matches open normally`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(condition: .site(host: "github.com"), target: .incognito)])
    var moved = false
    model.moveTabToSpace = { _, _ in
      moved = true
      return true
    }
    model.isIncognito = true
    model.receive(url: try #require(URL(string: "https://example.com")))
    #expect(model.selectedTab?.isPrivate == false)
    #expect(!model.isIncognito)
    #expect(!moved)
  }

  @Test func `disabled rules never route`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(enabled: false, condition: .anyLink, target: .incognito)])
    model.receive(url: try #require(URL(string: "https://example.com")))
    #expect(model.selectedTab?.isPrivate == false)
  }

  @Test func `handoff links follow the rules too`() throws {
    let (model, _) = try routedModel(rules: [AirTrafficRule(condition: .anyLink, target: .incognito)])
    let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    activity.webpageURL = URL(string: "https://example.com/handoff")
    model.receive(userActivity: activity)
    #expect(model.selectedTab?.isPrivate == true)
  }
}
