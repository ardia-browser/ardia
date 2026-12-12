import AppIntents
import Foundation

public nonisolated enum IntentFailure: Error, Hashable, CustomLocalizedStringResourceConvertible {
  case notWebPage
  case tabGone

  public var localizedStringResource: LocalizedStringResource {
    switch self {
    case .notWebPage: "Ardia opens web pages that start with http or https."
    case .tabGone: "That tab isn’t open anymore."
    }
  }
}
