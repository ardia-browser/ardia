import Foundation

nonisolated public struct PageHistoryItem: Hashable, Sendable, Identifiable {
  public let offset: Int
  public let title: String
  public let url: URL

  public var id: Int { offset }
}

nonisolated public struct PageHistory: Hashable, Sendable {
  public static let limit = 15

  public private(set) var back: [PageHistoryItem] = []
  public private(set) var forward: [PageHistoryItem] = []

  public init() {}

  public init(visitedBack: [(url: URL, title: String?)], visitedForward: [(url: URL, title: String?)]) {
    back = visitedBack.reversed().prefix(Self.limit).enumerated().map { index, entry in
      Self.item(offset: -(index + 1), entry)
    }
    forward = visitedForward.prefix(Self.limit).enumerated().map { index, entry in
      Self.item(offset: index + 1, entry)
    }
  }

  private static func item(offset: Int, _ entry: (url: URL, title: String?)) -> PageHistoryItem {
    let cleaned = PageRequestCopy.clean(entry.title ?? "", limit: 120).trimmingCharacters(in: .whitespacesAndNewlines)
    let title = cleaned.isEmpty ? PageHost.barText(url: entry.url, title: "") : cleaned
    return PageHistoryItem(offset: offset, title: title, url: entry.url)
  }
}
