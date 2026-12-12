import Foundation

nonisolated public enum PageMenuTile: String, Hashable, Sendable, CaseIterable, Identifiable {
  case reader
  case find
  case copyLink
  case share

  public var id: String { rawValue }

  public var title: String {
    switch self {
    case .reader: String(localized: "Reader")
    case .find: String(localized: "Find on Page")
    case .copyLink: String(localized: "Copy Link")
    case .share: String(localized: "Share")
    }
  }

  public var systemImage: String {
    switch self {
    case .reader: "doc.plaintext"
    case .find: "text.magnifyingglass"
    case .copyLink: "link"
    case .share: "square.and.arrow.up"
    }
  }
}
