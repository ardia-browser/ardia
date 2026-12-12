import AppIntents
import Foundation

public nonisolated struct TabEntityQuery: EntityStringQuery {
  public static let matchLimit = 50

  public init() {}

  @MainActor
  public func entities(for identifiers: [TabEntity.ID]) async throws -> [TabEntity] {
    let wanted = Set(identifiers.compactMap(IntentInput.tabID))
    return SystemLinkCenter.shared.openTabs().filter { wanted.contains($0.id.lowercased()) }.map(TabEntity.init)
  }

  @MainActor
  public func suggestedEntities() async throws -> [TabEntity] {
    SystemLinkCenter.shared.openTabs().map(TabEntity.init)
  }

  @MainActor
  public func entities(matching string: String) async throws -> [TabEntity] {
    let needle = LinkRules.label(string, limit: LinkRules.longestQuery)
    let tabs = SystemLinkCenter.shared.openTabs()
    guard !needle.isEmpty else { return tabs.map(TabEntity.init) }
    return tabs.filter { $0.title.localizedStandardContains(needle) || $0.url.localizedStandardContains(needle) }
      .prefix(Self.matchLimit)
      .map(TabEntity.init)
  }
}
