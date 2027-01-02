import Foundation

nonisolated enum PublicSuffixes {
  static let rules: Set<String> = {
    let list = Bundle.module.url(forResource: "public_suffix_list", withExtension: "dat")
    let text = list.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
    return Set(text.split(whereSeparator: \.isNewline).filter { !$0.hasPrefix("//") }.map { asciiHost(String($0)) })
  }()

  static func contains(_ name: String) -> Bool {
    guard let dot = name.firstIndex(of: ".") else { return true }
    return rules.contains(name) || rules.contains("*." + name) || (rules.contains("*" + name[dot...]) && !rules.contains("!" + name))
  }

  private static func asciiHost(_ rule: String) -> String {
    rule.utf8.allSatisfy { $0 < 0x80 } ? rule : URLComponents(string: "https://\(rule)")?.encodedHost ?? rule
  }
}
