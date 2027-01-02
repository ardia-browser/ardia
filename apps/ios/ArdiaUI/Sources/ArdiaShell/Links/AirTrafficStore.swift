import Foundation
import Observation

@Observable
public final class AirTrafficStore {
  nonisolated public static let mostRules = 100
  nonisolated public static let defaultsKey = "ardia.airTraffic.rules"

  private struct Entry {
    var text: String
    var rule: AirTrafficRule?
  }

  public private(set) var rules: [AirTrafficRule] = []
  @ObservationIgnored private var entries: [Entry] = []
  @ObservationIgnored public let matcher: any AirTrafficMatching
  @ObservationIgnored private let defaults: UserDefaults

  public init(defaults: UserDefaults = .standard, matcher: any AirTrafficMatching = SimpleAirTrafficMatcher()) {
    self.defaults = defaults
    self.matcher = matcher
    guard let data = defaults.data(forKey: Self.defaultsKey) else { return }
    var seen = Set<String>()
    entries = matcher.storedEntries(in: String(decoding: data, as: UTF8.self)).compactMap { text in
      let rule = try? JSONDecoder().decode(AirTrafficRule.self, from: Data(text.utf8))
      if let rule, !seen.insert(rule.id).inserted { return nil }
      return Entry(text: text, rule: rule)
    }
    rules = Self.shown(entries)
  }

  public var canAdd: Bool { rules.count < Self.mostRules }

  @discardableResult
  public func add(_ rule: AirTrafficRule) -> Bool {
    guard canAdd, !rules.contains(where: { $0.id == rule.id }), let entry = Self.entry(rule) else { return false }
    save(entries + [entry])
    return true
  }

  @discardableResult
  public func update(_ rule: AirTrafficRule) -> Bool {
    guard let index = entries.firstIndex(where: { $0.rule?.id == rule.id }) else { return false }
    guard entries[index].rule != rule else { return true }
    guard let entry = Self.entry(rule) else { return false }
    var next = entries
    next[index] = entry
    save(next)
    return true
  }

  public func setEnabled(id: String, _ enabled: Bool) {
    guard var rule = rules.first(where: { $0.id == id }) else { return }
    rule.enabled = enabled
    update(rule)
  }

  public func remove(ids: Set<String>) {
    let next = entries.filter { entry in !(entry.rule.map { ids.contains($0.id) } ?? false) }
    if next.count != entries.count { save(next) }
  }

  public func remove(atOffsets offsets: IndexSet) {
    remove(ids: Set(offsets.compactMap { rules.indices.contains($0) ? rules[$0].id : nil }))
  }

  public func move(fromOffsets source: IndexSet, toOffset destination: Int) {
    let valid = source.filter { rules.indices.contains($0) }
    guard let first = valid.first else { return }
    let places = entries.indices.filter { entries[$0].rule != nil }
    let target = min(max(destination, 0), rules.count)
    let landing = target > first ? places[target - 1] + 1 : places[target]
    let moving = valid.map { places[$0] }
    let order = entries.indices.filter { $0 < landing && !moving.contains($0) } + moving + entries.indices.filter { $0 >= landing && !moving.contains($0) }
    let next = order.map { entries[$0] }
    if Self.shown(next) != rules { save(next) }
  }

  public func problem(with condition: AirTrafficCondition) -> String? {
    matcher.problem(with: condition)
  }

  public func target(for href: String) -> AirTrafficTarget? {
    guard let id = matcher.firstMatch(in: rules, href: href) else { return nil }
    return rules.first { $0.id == id }?.target
  }

  private func save(_ next: [Entry]) {
    entries = next
    rules = Self.shown(next)
    defaults.set(Data("[\(next.map(\.text).joined(separator: ","))]".utf8), forKey: Self.defaultsKey)
  }

  private static func shown(_ entries: [Entry]) -> [AirTrafficRule] {
    Array(entries.compactMap(\.rule).prefix(mostRules))
  }

  private static func entry(_ rule: AirTrafficRule) -> Entry? {
    (try? JSONEncoder().encode(rule)).map { Entry(text: String(decoding: $0, as: UTF8.self), rule: rule) }
  }
}
