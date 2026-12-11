import Foundation

public enum SharedLink {
  public static let urlLimit = 32 * 1024
  public static let titleLimit = 300

  public enum Refusal: Error, Equatable, Sendable {
    case notWeb
    case tooLong
  }

  public static func check(_ text: String) -> Result<URL, Refusal> {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard trimmed.utf8.count <= urlLimit else { return .failure(.tooLong) }
    guard var components = URLComponents(string: trimmed), let scheme = components.scheme?.lowercased(),
          scheme == "http" || scheme == "https", let host = components.host, !host.isEmpty
    else { return .failure(.notWeb) }
    components.scheme = scheme
    scrub(&components)
    guard let url = components.url else { return .failure(.notWeb) }
    return .success(url)
  }

  public static func sendable(_ text: String?) -> URL? {
    guard let text, case .success(let url) = check(text) else { return nil }
    return url
  }

  public static func title(_ text: String) -> String {
    SystemText.label(scrubNested(text), limit: titleLimit)
  }

  private static func scrub(_ components: inout URLComponents) {
    components.user = nil
    components.password = nil
    if let items = components.percentEncodedQueryItems {
      let clean = items.map { URLQueryItem(name: $0.name, value: $0.value.map(scrubNested)) }
      if clean != items { components.percentEncodedQueryItems = clean }
    }
    if let fragment = components.percentEncodedFragment {
      let clean = fragment.split(separator: "&", omittingEmptySubsequences: false)
        .map { scrubNested(String($0)) }.joined(separator: "&")
      if clean != fragment { components.percentEncodedFragment = clean }
    }
  }

  private static let urlTokens = try! NSRegularExpression(
    pattern: #"(://)|%((?:25){0,3})(?:(3a%\2(?:2f)%\2(?:2f))|(2f|3f|23|40|3a|20|09|0a|0d|26(?=[a-z0-9_.~-]+(?:=|%\2(?:3d)))))|[/?#&@:+\s<>"\p{Cc}]"#,
    options: .caseInsensitive
  )

  private static func scrubNested(_ value: String) -> String {
    guard value.contains("@") || value.contains("%40") || value.contains("%25") else { return value }
    let source = value as NSString
    let units = Array(value.utf16)
    let range = NSRange(location: 0, length: units.count)
    var start = 0
    var authorityDepth = 0
    var activeDepths: [Int] = []
    var passwordDepths: Set<Int> = []
    var copied = 0
    var clean = ""
    var endOfUserInfo: Int?

    func finishAuthority() {
      guard let endOfUserInfo else { return }
      clean += source.substring(with: NSRange(location: copied, length: start - copied))
      copied = endOfUserInfo
    }

    for token in urlTokens.matches(in: value, range: range) {
      let position = token.range.location
      let end = NSMaxRange(token.range)
      let escaped = token.range(at: 2)
      let depth = escaped.location == NSNotFound ? 0 : escaped.length / 2 + 1
      if token.range(at: 1).location != NSNotFound || token.range(at: 3).location != NSNotFound {
        guard hasScheme(before: position, in: units) else { continue }
        finishAuthority()
        endOfUserInfo = nil
        authorityDepth = depth
        activeDepths = depth == 0 ? [0, 1] : [depth]
        passwordDepths.removeAll()
        start = end
        continue
      }
      guard !activeDepths.isEmpty else { continue }

      let code = token.range(at: 4)
      let symbol = source.substring(with: depth == 0 ? token.range : code).lowercased()
      switch symbol {
      case "@", "40":
        let afterPlus = position > start && units[position - 1] == UInt16(UInt8(ascii: "+"))
        let matching = activeDepths.filter { $0 == depth || depth == 0 && authorityDepth > 0 }
        if position > start, end < units.count, isHostStart(units[end]),
          matching.contains(where: { !afterPlus || passwordDepths.contains($0) }) {
          endOfUserInfo = end
        }
        activeDepths.removeAll { matching.contains($0) }
      case ":", "3a":
        for candidate in activeDepths where depth == 0 || depth == max(1, candidate) {
          passwordDepths.insert(candidate)
        }
      case "+":
        break
      case "26":
        activeDepths.removeAll { $0 == depth && !passwordDepths.contains($0) }
      case "20", "09", "0a", "0d":
        activeDepths.removeAll { $0 <= depth && !passwordDepths.contains($0) }
      default:
        activeDepths.removeAll { depth == 0 || $0 == depth }
      }
    }

    finishAuthority()
    guard copied > 0 else { return value }
    return clean + source.substring(from: copied)
  }

  private static func hasScheme(before position: Int, in units: [UInt16]) -> Bool {
    var index = position
    while index > 0 {
      index -= 1
      let unit = units[index]
      if (unit | 32) >= 97 && (unit | 32) <= 122 { return true }
      if !(48...57).contains(unit) && unit != 43 && unit != 45 && unit != 46 { return false }
    }
    return false
  }

  private static func isHostStart(_ unit: UInt16) -> Bool {
    (48...57).contains(unit) || (97...122).contains(unit | 32) || unit >= 128
      || unit == 37 || unit == 45 || unit == 91 || unit == 95
  }
}
