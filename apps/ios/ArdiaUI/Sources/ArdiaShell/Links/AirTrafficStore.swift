import Foundation
import Observation

@Observable
public final class AirTrafficStore {
  nonisolated public static let mostRules = 100
  nonisolated public static let defaultsKey = "ardia.airTraffic.rules"

  public private(set) var rules: [AirTrafficRule]
  @ObservationIgnored private var kept: [RawJSON]
  @ObservationIgnored public let matcher: any AirTrafficMatching
  @ObservationIgnored private let defaults: UserDefaults

  public init(defaults: UserDefaults = .standard, matcher: any AirTrafficMatching = SimpleAirTrafficMatcher()) {
    self.defaults = defaults
    self.matcher = matcher
    let loaded = Self.loadEntries(from: defaults)
    rules = loaded.rules
    kept = loaded.kept
  }

  public var canAdd: Bool { rules.count < Self.mostRules }

  @discardableResult
  public func add(_ rule: AirTrafficRule) -> Bool {
    guard canAdd, !rules.contains(where: { $0.id == rule.id }) else { return false }
    rules.append(rule)
    save()
    return true
  }

  @discardableResult
  public func update(_ rule: AirTrafficRule) -> Bool {
    guard let index = rules.firstIndex(where: { $0.id == rule.id }) else { return false }
    guard rules[index] != rule else { return true }
    rules[index] = rule
    save()
    return true
  }

  public func setEnabled(id: String, _ enabled: Bool) {
    guard let index = rules.firstIndex(where: { $0.id == id }), rules[index].enabled != enabled else { return }
    rules[index].enabled = enabled
    save()
  }

  public func remove(ids: Set<String>) {
    let before = rules.count
    rules.removeAll { ids.contains($0.id) }
    if rules.count != before { save() }
  }

  public func remove(atOffsets offsets: IndexSet) {
    remove(ids: Set(offsets.compactMap { rules.indices.contains($0) ? rules[$0].id : nil }))
  }

  public func move(fromOffsets source: IndexSet, toOffset destination: Int) {
    let valid = IndexSet(source.filter { rules.indices.contains($0) })
    guard !valid.isEmpty else { return }
    let moving = valid.map { rules[$0] }
    var rest = rules.enumerated().filter { !valid.contains($0.offset) }.map(\.element)
    let landing = min(max(destination - valid.count(in: 0..<min(max(destination, 0), rules.count)), 0), rest.count)
    rest.insert(contentsOf: moving, at: landing)
    guard rest != rules else { return }
    rules = rest
    save()
  }

  public func problem(with condition: AirTrafficCondition) -> String? {
    matcher.problem(with: condition)
  }

  public func target(for href: String) -> AirTrafficTarget? {
    guard let id = matcher.firstMatch(in: rules, href: href) else { return nil }
    return rules.first { $0.id == id }?.target
  }

  private func save() {
    let entries = rules.map(StoredEntry.rule) + kept.map(StoredEntry.raw)
    guard let data = try? JSONEncoder().encode(entries) else { return }
    defaults.set(data, forKey: Self.defaultsKey)
  }

  static func load(from defaults: UserDefaults) -> [AirTrafficRule] {
    loadEntries(from: defaults).rules
  }

  static func loadEntries(from defaults: UserDefaults) -> (rules: [AirTrafficRule], kept: [RawJSON]) {
    guard let data = defaults.data(forKey: defaultsKey),
      let entries = try? JSONDecoder().decode([DecodedEntry].self, from: data)
    else { return ([], []) }
    var rules: [AirTrafficRule] = []
    var kept: [RawJSON] = []
    var seen = Set<String>()
    for entry in entries {
      switch entry {
      case .rule(let rule, let raw):
        guard seen.insert(rule.id).inserted else { continue }
        if rules.count < mostRules {
          rules.append(rule)
        } else {
          kept.append(raw)
        }
      case .raw(let raw):
        kept.append(raw)
      }
    }
    return (rules, kept)
  }
}

nonisolated enum RawJSON: Equatable, Sendable, Codable {
  case null
  case bool(Bool)
  case int(Int64)
  case uint(UInt64)
  case double(Double)
  case string(String)
  case array([RawJSON])
  case object([String: RawJSON])

  init(from decoder: any Decoder) throws {
    if let container = try? decoder.container(keyedBy: DynamicKey.self) {
      var dict: [String: RawJSON] = [:]
      dict.reserveCapacity(container.allKeys.count)
      for key in container.allKeys {
        dict[key.stringValue] = try container.decode(RawJSON.self, forKey: key)
      }
      self = .object(dict)
    } else if var container = try? decoder.unkeyedContainer() {
      var values: [RawJSON] = []
      if let count = container.count { values.reserveCapacity(count) }
      while !container.isAtEnd {
        values.append(try container.decode(RawJSON.self))
      }
      self = .array(values)
    } else {
      let container = try decoder.singleValueContainer()
      if container.decodeNil() {
        self = .null
      } else if let value = try? container.decode(Bool.self) {
        self = .bool(value)
      } else if let value = try? container.decode(Int64.self) {
        self = .int(value)
      } else if let value = try? container.decode(UInt64.self) {
        self = .uint(value)
      } else if let value = try? container.decode(Double.self) {
        self = .double(value)
      } else if let value = try? container.decode(String.self) {
        self = .string(value)
      } else {
        throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unsupported JSON value")
      }
    }
  }

  func encode(to encoder: any Encoder) throws {
    switch self {
    case .null:
      var container = encoder.singleValueContainer()
      try container.encodeNil()
    case .bool(let value):
      var container = encoder.singleValueContainer()
      try container.encode(value)
    case .int(let value):
      var container = encoder.singleValueContainer()
      try container.encode(value)
    case .uint(let value):
      var container = encoder.singleValueContainer()
      try container.encode(value)
    case .double(let value):
      var container = encoder.singleValueContainer()
      try container.encode(value)
    case .string(let value):
      var container = encoder.singleValueContainer()
      try container.encode(value)
    case .array(let values):
      var container = encoder.unkeyedContainer()
      for value in values { try container.encode(value) }
    case .object(let dict):
      var container = encoder.container(keyedBy: DynamicKey.self)
      for (key, value) in dict {
        try container.encode(value, forKey: DynamicKey(stringValue: key))
      }
    }
  }
}

nonisolated private struct DynamicKey: CodingKey {
  var stringValue: String
  var intValue: Int?

  init(stringValue: String) {
    self.stringValue = stringValue
    self.intValue = nil
  }

  init?(intValue: Int) {
    self.stringValue = String(intValue)
    self.intValue = intValue
  }
}

nonisolated private enum DecodedEntry: Decodable {
  case rule(AirTrafficRule, RawJSON)
  case raw(RawJSON)

  init(from decoder: any Decoder) throws {
    let raw = try RawJSON(from: decoder)
    if let rule = try? AirTrafficRule(from: decoder) {
      self = .rule(rule, raw)
    } else {
      self = .raw(raw)
    }
  }
}

nonisolated private enum StoredEntry: Encodable {
  case rule(AirTrafficRule)
  case raw(RawJSON)

  func encode(to encoder: any Encoder) throws {
    switch self {
    case .rule(let rule): try rule.encode(to: encoder)
    case .raw(let raw): try raw.encode(to: encoder)
    }
  }
}
