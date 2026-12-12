import Foundation

public nonisolated enum QuickAction: String, CaseIterable, Hashable, Sendable {
  case search = "com.ardia.browser.ios.search"
  case voiceSearch = "com.ardia.browser.ios.voice"
  case incognito = "com.ardia.browser.ios.incognito"

  public var title: LocalizedStringResource {
    switch self {
    case .search: "Search"
    case .voiceSearch: "Voice Search"
    case .incognito: "New Incognito Tab"
    }
  }

  public var symbol: String {
    switch self {
    case .search: "magnifyingglass"
    case .voiceSearch: "mic"
    case .incognito: "eyes"
    }
  }

  public var request: SystemRequest {
    switch self {
    case .search: .search(query: nil)
    case .voiceSearch: .voiceSearch
    case .incognito: .incognito
    }
  }

  public init?(type: String) {
    self.init(rawValue: type)
  }
}
