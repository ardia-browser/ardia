import ArdiaDesign
import Foundation
import os

nonisolated struct PublicSuffixes: Sendable {
  private static let log = Logger(subsystem: AppIdentity.current.bundleRoot, category: "blocker")

  static let shared = load(from: Bundle.module.url(forResource: "public_suffix_list", withExtension: "dat")) { reason in
    log.error("Public suffix list unavailable; failing safe: \(reason, privacy: .public)")
  }

  private let rules: Set<String>

  var isLoaded: Bool { !rules.isEmpty }

  static func load(from url: URL?, onFailure: (String) -> Void = { _ in }) -> PublicSuffixes {
    guard let url else {
      onFailure("bundled public_suffix_list.dat is missing")
      return PublicSuffixes(rules: [])
    }
    let text: String
    do {
      text = try String(contentsOf: url, encoding: .utf8)
    } catch {
      onFailure("could not read \(url.lastPathComponent): \(error.localizedDescription)")
      return PublicSuffixes(rules: [])
    }
    let parsed = Set(
      text.split(whereSeparator: \.isNewline)
        .map { $0.trimmingCharacters(in: .whitespaces) }
        .filter { !$0.isEmpty && !$0.hasPrefix("//") }
        .map { asciiHost($0) }
    )
    if parsed.allSatisfy({ $0.hasPrefix("!") }) {
      onFailure("\(url.lastPathComponent) contained no rules")
      return PublicSuffixes(rules: [])
    }
    return PublicSuffixes(rules: parsed)
  }

  func contains(_ name: String) -> Bool {
    guard isLoaded else { return true }
    guard let dot = name.firstIndex(of: ".") else { return true }
    return rules.contains(name) || rules.contains("*." + name) || (rules.contains("*" + name[dot...]) && !rules.contains("!" + name))
  }

  static func contains(_ name: String) -> Bool {
    shared.contains(name)
  }

  private static func asciiHost(_ rule: String) -> String {
    rule.utf8.allSatisfy { $0 < 0x80 } ? rule : URLComponents(string: "https://\(rule)")?.encodedHost ?? rule
  }
}
