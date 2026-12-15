import Foundation

public nonisolated enum TranslationAvailability: Hashable, Sendable {
  case installed
  case needsDownload
  case unsupported
}

public nonisolated enum TranslationRoute: Hashable, Sendable {
  case hidden
  case onDevice
  case web
}

public nonisolated enum PageTranslation {
  static let confidentDetection = 0.6
  static let shortestSample = 80

  public static func route(pageLanguage: String?, target: String, availability: TranslationAvailability?, isPrivate: Bool) -> TranslationRoute {
    if let pageLanguage, sameLanguage(pageLanguage, target) { return .hidden }
    guard pageLanguage != nil, let availability else { return isPrivate ? .hidden : .web }
    switch availability {
    case .installed, .needsDownload: return .onDevice
    case .unsupported: return isPrivate ? .hidden : .web
    }
  }

  public static func pageLanguage(declared: String, detected: String?, confidence: Double, sampleLength: Int) -> String? {
    let declaredCode = isLanguageCode(declared) ? declared : nil
    if let detected, isLanguageCode(detected), confidence >= confidentDetection, sampleLength >= shortestSample { return detected }
    return declaredCode ?? (detected.flatMap { isLanguageCode($0) && sampleLength >= shortestSample ? $0 : nil })
  }

  public static func sameLanguage(_ first: String, _ second: String) -> Bool {
    let a = Locale.Language(identifier: first)
    let b = Locale.Language(identifier: second)
    guard let codeA = a.languageCode?.identifier.lowercased(), let codeB = b.languageCode?.identifier.lowercased() else { return false }
    guard codeA == codeB else { return false }
    guard codeA == "zh" else { return true }
    return isTraditionalChinese(a) == isTraditionalChinese(b)
  }

  static func isTraditionalChinese(_ language: Locale.Language) -> Bool {
    if let script = language.script?.identifier { return script == "Hant" }
    return ["TW", "HK", "MO"].contains(language.region?.identifier ?? "")
  }

  static let proxyHostSuffix = ".translate.goog"
  static let startHost = "translate.google.com"

  public static func url(translating page: URL, into language: String) -> URL? {
    guard let scheme = page.scheme?.lowercased(), scheme == "https" || scheme == "http", page.host() != nil, isLanguageCode(language) else { return nil }
    var components = URLComponents()
    components.scheme = "https"
    components.host = startHost
    components.path = "/translate"
    components.queryItems = [
      URLQueryItem(name: "sl", value: "auto"),
      URLQueryItem(name: "tl", value: language),
      URLQueryItem(name: "u", value: page.absoluteString),
    ]
    return components.url
  }

  public static func chosenLanguage(in url: URL) -> String? {
    guard let host = url.host()?.lowercased(), let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else { return nil }
    let name: String
    if host.hasSuffix(proxyHostSuffix) {
      name = "_x_tr_tl"
    } else if host == startHost, url.path() == "/translate" {
      name = "tl"
    } else {
      return nil
    }
    guard let value = items.last(where: { $0.name == name })?.value, isLanguageCode(value) else { return nil }
    return value
  }

  public static func isTranslated(_ url: URL) -> Bool {
    guard let host = url.host()?.lowercased() else { return false }
    return host.hasSuffix(proxyHostSuffix) || host == startHost
  }

  public static func systemLanguage(preferred: [String] = Locale.preferredLanguages) -> String {
    guard let first = preferred.first else { return "en" }
    let language = Locale.Language(identifier: first)
    let code = language.languageCode?.identifier ?? String(first.prefix(2))
    if code == "zh" {
      let traditional = language.script?.identifier == "Hant" || language.region?.identifier == "TW" || language.region?.identifier == "HK"
      return traditional ? "zh-TW" : "zh-CN"
    }
    return isLanguageCode(code) ? code : "en"
  }

  public static func displayName(of language: String, in locale: Locale = .current) -> String? {
    locale.localizedString(forIdentifier: language)
  }

  public static func asks(isPrivate: Bool, confirmed: Bool) -> Bool {
    isPrivate || !confirmed
  }

  public static func isLanguageCode(_ value: String) -> Bool {
    guard (2...12).contains(value.count), value != "auto" else { return false }
    return value.allSatisfy { $0.isASCII && ($0.isLetter || $0 == "-" || $0 == "_") } && value.first?.isLetter == true
  }
}
