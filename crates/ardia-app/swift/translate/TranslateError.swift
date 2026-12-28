import AppKit
import NaturalLanguage
import SwiftUI
@_weakLinked import Translation

enum TranslateError: LocalizedError {
  case unavailable, noWindow
  var errorDescription: String? {
    switch self {
    case .unavailable: return "needs macOS 26"
    case .noWindow: return "no window to ask in"
    }
  }
}

@available(macOS 26.0, *)
enum SessionFailure: String, LocalizedError {
  case notInstalled = "not_installed"
  case unsupportedPair = "unsupported_pair"
  case internalError = "internal"
  case other

  init(_ error: Error) {
    switch error {
    case TranslationError.notInstalled: self = .notInstalled
    case TranslationError.unsupportedSourceLanguage, TranslationError.unsupportedTargetLanguage, TranslationError.unsupportedLanguagePairing: self = .unsupportedPair
    case TranslationError.internalError: self = .internalError
    default: self = .other
    }
  }

  var errorDescription: String? { rawValue }

  var failsEveryPassage: Bool { self == .notInstalled || self == .unsupportedPair }
}
