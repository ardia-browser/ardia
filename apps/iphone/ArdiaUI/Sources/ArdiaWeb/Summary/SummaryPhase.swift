import Foundation

nonisolated public enum SummaryPhase: Hashable, Sendable {
  case reading
  case writing(String)
  case done(String)
  case unavailable(SummaryUnavailable)
}

nonisolated public enum SummaryUnavailable: Hashable, Sendable {
  case turnedOff
  case deviceNotEligible
  case intelligenceOff
  case modelNotReady
  case noText
  case failed

  public var title: String {
    switch self {
    case .turnedOff: String(localized: "Summaries Are Off")
    case .deviceNotEligible: String(localized: "Not Available on This iPhone")
    case .intelligenceOff: String(localized: "Apple Intelligence Is Off")
    case .modelNotReady: String(localized: "Getting Ready")
    case .noText: String(localized: "Nothing to Summarize")
    case .failed: String(localized: "Couldn’t Summarize")
    }
  }

  public var message: String {
    switch self {
    case .turnedOff: String(localized: "Turn on Summarize in Settings > Experimental.")
    case .deviceNotEligible: String(localized: "Summaries need an iPhone that supports Apple Intelligence.")
    case .intelligenceOff: String(localized: "Turn on Apple Intelligence in Settings to summarize pages.")
    case .modelNotReady: String(localized: "Apple Intelligence is still downloading. Try again soon.")
    case .noText: String(localized: "This page doesn’t have enough text.")
    case .failed: String(localized: "Something went wrong. Try again.")
    }
  }
}

nonisolated public enum SummaryInput {
  public static let longestCharacters = 12_000
  public static let fewestWords = 80

  public static func prepare(_ text: String) -> String? {
    let words = text.split(whereSeparator: \.isWhitespace)
    guard words.count >= fewestWords else { return nil }
    var result = ""
    for word in words {
      if result.count + word.count + 1 > longestCharacters { break }
      if !result.isEmpty { result.append(" ") }
      result.append(contentsOf: word)
    }
    return result
  }
}
