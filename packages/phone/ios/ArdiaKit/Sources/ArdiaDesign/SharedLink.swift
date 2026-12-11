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
    guard text.contains("@") || text.contains("%40") else { return SystemText.label(text, limit: titleLimit) }
    let url = /(?i)\b[a-z][a-z0-9+.-]*(?::\/\/|%3a%2f%2f)[^\s<>"\p{Cc}]+/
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
      let clean = scrubNested(fragment)
      if clean != fragment { components.percentEncodedFragment = clean }
    }
  }

  private static func scrubNested(_ value: String) -> String {
    guard value.contains("@") || value.contains("%40") else { return value }
    let decoded = value.removingPercentEncoding ?? value
    let userInfo = /(?i)\b[a-z][a-z0-9+.-]*:\/\/([^&\s\/?#<>"\p{Cc}]+@)/
    let credentials = decoded.matches(of: userInfo).map { $0.1 }
    guard !credentials.isEmpty else { return value }
    if decoded == value {
      var clean = value
      for match in credentials.reversed() { clean.removeSubrange(match.startIndex..<match.endIndex) }
      return clean
    }

    let bytes = Array(value.utf8)
    var offsets: [Int] = []
    var offset = 0
    while offset < bytes.count {
      offsets.append(offset)
      offset += bytes[offset] == 37 ? 3 : 1
    }
    offsets.append(bytes.count)
    var clean = bytes
    for match in credentials.reversed() {
      let start = decoded.utf8.distance(from: decoded.utf8.startIndex, to: match.startIndex)
      let end = decoded.utf8.distance(from: decoded.utf8.startIndex, to: match.endIndex)
      clean.removeSubrange(offsets[start]..<offsets[end])
    }
    return String(decoding: clean, as: UTF8.self)
  }
}
