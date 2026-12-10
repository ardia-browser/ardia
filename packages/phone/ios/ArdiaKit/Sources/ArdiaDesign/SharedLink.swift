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
    guard var components = URLComponents(string: strippingCredentials(trimmed)), let scheme = components.scheme?.lowercased(),
          scheme == "http" || scheme == "https", let host = components.host, !host.isEmpty
    else { return .failure(.notWeb) }
    components.scheme = scheme
    components.user = nil
    components.password = nil
    guard let url = components.url else { return .failure(.notWeb) }
    return .success(url)
  }

  public static func sendable(_ text: String?) -> URL? {
    guard let text, case .success(let url) = check(text) else { return nil }
    return url
  }

  public static func title(_ text: String) -> String {
    SystemText.label(strippingCredentials(text), limit: titleLimit)
  }

  private static func strippingCredentials(_ text: String) -> String {
    let plain = #"(?<![a-zA-Z0-9+.-])([a-zA-Z][a-zA-Z0-9+.-]*://)[^\s/?#<>"\p{Cc}]+@"#
    let encoded = #"(?i)(?<![a-z0-9+.-])([a-z][a-z0-9+.-]*%3a%2f%2f)(?:(?!%2f|%3f|%23|%26|%40)[^\s/?#&<>"\p{Cc}])+%40"#
    let clean = text.contains("@") ? text.replacingOccurrences(of: plain, with: "$1", options: .regularExpression) : text
    return clean.contains("%40") ? clean.replacingOccurrences(of: encoded, with: "$1", options: .regularExpression) : clean
  }
}
