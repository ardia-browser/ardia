import ArdiaDesign
import Foundation
import os

nonisolated struct PublicSuffixes: Sendable {
  static let ruleCount = 10_419

  private static let log = Logger(subsystem: AppIdentity.current.bundleRoot, category: "blocker")

  static let bundledList = Bundle.module.url(forResource: "public_suffix_list", withExtension: "dat")

  static let shared = PublicSuffixes(list: bundledList) { error in
    log.error("The public suffix list can't be read, so a site covers only itself: \(String(describing: error), privacy: .public)")
  }

  private let rules: Set<String>?

  init(list: URL?, onFailure: (any Error) -> Void) {
    do {
      guard let list else { throw CocoaError(.fileNoSuchFile) }
      let text = try String(contentsOf: list, encoding: .utf8)
      guard text.utf8.last == UInt8(ascii: "\n") else { throw CocoaError(.fileReadCorruptFile) }
      let lines = text.split(whereSeparator: \.isNewline).filter { !$0.hasPrefix("//") }
      guard lines.count == Self.ruleCount else { throw CocoaError(.fileReadCorruptFile) }
      rules = Set(lines.map { Self.asciiHost(String($0)) })
    } catch {
      rules = nil
      onFailure(error)
    }
  }

  func contains(_ name: String) -> Bool {
    guard let rules, let dot = name.firstIndex(of: ".") else { return true }
    return rules.contains(name) || rules.contains("*." + name) || (rules.contains("*" + name[dot...]) && !rules.contains("!" + name))
  }

  private static func asciiHost(_ rule: String) -> String {
    rule.utf8.allSatisfy { $0 < 0x80 } ? rule : URLComponents(string: "https://\(rule)")?.encodedHost ?? rule
  }
}
