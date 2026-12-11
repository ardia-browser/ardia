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
    guard text.contains("@") || text.contains("%40") || text.contains("%25") else { return SystemText.label(text, limit: titleLimit) }
    let url = /(?i)\b[a-z][a-z0-9+.-]*(?::\/\/|%(?:25){0,3}3a%(?:25){0,3}2f%(?:25){0,3}2f)[^\s<>"\p{Cc}]+/
    let clean = text.replacing(url) { match in
      let token = String(match.output)
      guard var components = URLComponents(string: token), components.host != nil else {
        return scrubNested(token)
      }
      let original = components
      scrub(&components)
      return components == original ? token : (components.string ?? token)
    }
    return SystemText.label(clean, limit: titleLimit)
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

  private static let nestedCredentials: [NSRegularExpression] = {
    let boundary = #"%(?:25){0,3}(?:20|09|0a|0d)[a-z][a-z0-9+.-]*(?:://|%(?:25){0,3}3a)"#
    let character = #"[^/?#&@\s<>"\p{Cc}]"#

    func pattern(_ separator: String, _ userInfo: String, _ at: String) -> NSRegularExpression {
      try! NSRegularExpression(pattern: "(?<=[a-z0-9+.-])(\(separator))\(userInfo)\(at)", options: .caseInsensitive)
    }

    let literal = pattern("://", "(?:(?!\(boundary))\(character))++", "@")
    let escaped = (0...4).map { depth in
      let escape = "%" + String(repeating: "25", count: max(0, depth - 1))
      let separator = depth == 0 ? "://" : "\(escape)3a\(escape)2f\(escape)2f"
      let at = depth == 0 ? "%40" : "(?:@|\(escape)40)"
      let end = "\(boundary)|\(escape)(?:2f|3f|23|40)"
      let colon = "(?::|\(escape)3a)"
      let field = "\(escape)26[a-z0-9_.~-]+(?:=|\(escape)3d)"
      let user = "(?:(?!\(end)|\(colon)|\(field))\(character))"
      let password = "(?:(?!\(end))\(character))"
      let userInfo = "(?:\(user)*+\(colon)\(password)*+|\(user)++)"
      return pattern(separator, userInfo, at)
    }
    return [literal] + escaped
  }()

  private static func scrubNested(_ value: String) -> String {
    guard value.contains("@") || value.contains("%40") || value.contains("%25") else { return value }
    return nestedCredentials.reduce(value) { text, pattern in
      pattern.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "$1")
    }
  }
}
