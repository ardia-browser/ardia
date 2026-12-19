import AppIntents
import ArdiaSystem
import Foundation

public struct MacSpaceEntity: AppEntity {
  public static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Mac Space", numericFormat: "\(placeholder: .int) Mac Spaces")
  public static let defaultQuery = MacSpaceEntityQuery()

  public let id: String

  @Property(title: "Name")
  public var name: String

  @Property(title: "Computer")
  public var macName: String

  public var symbol: String?
  public var showsMac: Bool

  public init(_ option: MacSpaceOption) {
    id = option.id
    showsMac = option.macCount > 1
    symbol = Self.symbol(for: option.space)
    name = option.space.name
    macName = option.mac.name
  }

  static func symbol(for space: SystemSpace) -> String? {
    guard let icon = space.icon, !icon.isEmpty, icon.unicodeScalars.allSatisfy(\.isASCII) else { return nil }
    return icon
  }

  public var displayRepresentation: DisplayRepresentation {
    DisplayRepresentation(
      title: "\(name)",
      subtitle: showsMac ? "\(macName)" : nil,
      image: DisplayRepresentation.Image(systemName: symbol ?? "square.stack")
    )
  }
}

public nonisolated struct MacSpaceEntityQuery: EntityStringQuery {
  let send: MacSend?

  public init() {
    send = nil
  }

  init(send: MacSend) {
    self.send = send
  }

  @MainActor
  public func entities(for identifiers: [MacSpaceEntity.ID]) async throws -> [MacSpaceEntity] {
    let send = send ?? .shared
    return MacSpaceChoice.known(identifiers, in: await send.options()).map(MacSpaceEntity.init)
  }

  @MainActor
  public func suggestedEntities() async throws -> [MacSpaceEntity] {
    let send = send ?? .shared
    guard send.revealsSpaces else { return [] }
    return await send.options().map(MacSpaceEntity.init)
  }

  @MainActor
  public func entities(matching string: String) async throws -> [MacSpaceEntity] {
    let send = send ?? .shared
    guard send.revealsSpaces else { return [] }
    return MacSpaceChoice.matching(string, in: await send.options()).map(MacSpaceEntity.init)
  }

  @MainActor
  public func defaultResult() async -> MacSpaceEntity? {
    let send = send ?? .shared
    guard send.revealsSpaces else { return nil }
    return await send.options().first.map(MacSpaceEntity.init)
  }
}
