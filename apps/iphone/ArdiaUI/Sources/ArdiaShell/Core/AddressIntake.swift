import ArdiaDesign
import Foundation

public enum AddressIntake {
  public enum Route: Equatable {
    case load(ValidatedUrl)
    case search(String)
    case refused
    case ignored
  }

  public static let longestQuery = 2048
  static let blockedSchemes: Set<String> = ["javascript", "data", "blob", "file", "vbscript", "view-source"]

  public static func route(_ input: UntrustedText, core: any CoreServices) -> Route {
    let text = joined(input.text)
    guard !text.isEmpty else { return .ignored }
    if let scheme = scheme(of: text), blockedSchemes.contains(scheme) { return .refused }
    if let validated = try? core.validateExternalUrl(text, source: .pasted) {
      guard case .web = validated.kind, let scheme = scheme(of: validated.url), !blockedSchemes.contains(scheme) else { return .refused }
      return .load(validated)
    }
    if text.contains("://") || scheme(of: text).map({ !$0.isEmpty && !text.contains(" ") }) == true { return .refused }
    return .search(UntrustedText.clamp(text, toUTF8: longestQuery))
  }

  static func joined(_ text: String) -> String {
    let cleaned = String(String.UnicodeScalarView(text.unicodeScalars.filter { !isInvisible($0) }))
    let lines = cleaned.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    guard lines.count > 1 else { return lines.first ?? "" }
    let looksLikeOneAddress = lines.allSatisfy { !$0.contains(" ") } && lines[0].contains(".")
    return lines.joined(separator: looksLikeOneAddress ? "" : " ")
  }

  static func isInvisible(_ scalar: Unicode.Scalar) -> Bool {
    if scalar.properties.isWhitespace || scalar == "\n" { return false }
    switch scalar.properties.generalCategory {
    case .control, .format: return true
    default: return false
    }
  }

  static func scheme(of text: String) -> String? {
    guard let colon = text.firstIndex(of: ":") else { return nil }
    let scheme = text[..<colon]
    guard let first = scheme.first, first.isASCII, first.isLetter,
      scheme.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "+-.".contains($0)) })
    else { return nil }
    return scheme.lowercased()
  }
}

extension Toast {
  public static func refusedAddress() -> Toast {
    Toast(key: "refused", title: String(localized: "Can’t Open This Address"), systemImage: "exclamationmark.triangle", outcome: .error)
  }
}
