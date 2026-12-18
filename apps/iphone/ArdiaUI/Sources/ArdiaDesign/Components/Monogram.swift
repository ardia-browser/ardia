import Foundation

nonisolated public struct Monogram: Hashable, Sendable {
  public let letter: Character?
  public let colors: [RGB]

  static let palette: [RGB] = [0x5E6AD2, 0x2F9E8F, 0xD9663F, 0x8A5CC7, 0x3A8DDE, 0xC2477A, 0x5F9E3A, 0xB8862B].map(RGB.init(hex:))
  static let neutral = RGB(hex: 0x8E8E93)

  public init(pageURL: String?) {
    let host = Self.host(of: pageURL)
    letter = Self.letter(of: host)
    colors = Self.tileGradient(Self.tint(of: host))
  }

  public static func host(of url: String?) -> String? {
    guard let text = url?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
    guard let schemeEnd = text.range(of: "://") else { return nil }
    let scheme = text[..<schemeEnd.lowerBound]
    guard let first = scheme.first, first.isASCII, first.isLetter,
      scheme.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "+.-".contains($0)) })
    else { return nil }
    var authority = text[schemeEnd.upperBound...].prefix { !"/?#".contains($0) }
    if let at = authority.lastIndex(of: "@") { authority = authority[authority.index(after: at)...] }
    let host: Substring =
      if authority.hasPrefix("[") { authority.prefix { $0 != "]" } + (authority.contains("]") ? "]" : "") }
      else { authority.prefix { $0 != ":" } }
    let lowered = host.lowercased()
    guard !lowered.isEmpty else { return nil }
    return lowered.hasPrefix("www.") ? String(lowered.dropFirst(4)) : lowered
  }

  static let secondLevels: Set<String> = ["ac", "co", "com", "edu", "gov", "ltd", "mil", "ne", "net", "nhs", "or", "org", "plc", "sch"]

  public static func letter(of host: String?) -> Character? {
    guard let label = siteLabel(of: host) else { return nil }
    for character in label where character.isLetter || character.isNumber {
      return Character(character.uppercased())
    }
    return nil
  }

  public static func siteLabel(of host: String?) -> String? {
    guard var host = host?.lowercased(), !host.isEmpty else { return nil }
    if host.hasSuffix(".") { host.removeLast() }
    guard !host.hasPrefix("["), !isIPv4(host) else { return nil }
    let labels = host.split(separator: ".").map { Punycode.decodeLabel(String($0)) }.filter { !$0.isEmpty }
    guard let last = labels.last else { return nil }
    guard labels.count > 1 else { return last }
    let tld = labels[labels.count - 1]
    let second = labels[labels.count - 2]
    if labels.count > 2, tld.count == 2, secondLevels.contains(second) {
      return labels[labels.count - 3]
    }
    return second
  }

  static func isIPv4(_ host: String) -> Bool {
    let parts = host.split(separator: ".", omittingEmptySubsequences: false)
    return parts.count == 4 && parts.allSatisfy { part in !part.isEmpty && part.count <= 3 && part.allSatisfy(\.isASCII) && part.allSatisfy(\.isNumber) }
  }

  public static func hash(_ host: String) -> UInt32 {
    var value: UInt32 = 5381
    for scalar in host.unicodeScalars {
      value = value &* 33 &+ scalar.value
    }
    return value
  }

  public static func tint(of host: String?) -> RGB {
    guard let host else { return neutral }
    return palette[Int(hash(host) % UInt32(palette.count))]
  }

  public static func tileGradient(_ tint: RGB) -> [RGB] {
    [tint.mixed(with: .white, amount: 0.1).snapped, tint.mixed(with: .black, amount: 0.05).snapped]
  }
}
