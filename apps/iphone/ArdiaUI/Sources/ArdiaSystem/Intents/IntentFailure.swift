import AppIntents
import Foundation

public nonisolated enum IntentFailure: Error, Hashable, CustomLocalizedStringResourceConvertible {
  case notWebPage
  case tabGone
  case bookmarkGone
  case noPage
  case privatePage
  case pageNotLoaded
  case summaryUnavailable(String)

  public var localizedStringResource: LocalizedStringResource {
    switch self {
    case .notWebPage: "Ardia opens web pages that start with http or https."
    case .tabGone: "That tab isn’t open anymore."
    case .bookmarkGone: "That bookmark isn’t available anymore."
    case .noPage: "There’s no page open in Ardia."
    case .privatePage: "Incognito pages stay out of Siri and Shortcuts."
    case .pageNotLoaded: "Open the tab in Ardia, then try again."
    case .summaryUnavailable(let message): "\(message)"
    }
  }
}
