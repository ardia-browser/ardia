import ArdiaDesign
import Observation
import SwiftUI

nonisolated public struct SpaceEntry: Identifiable, Hashable, Sendable {
  public var id: String
  public var name: String
  public var symbol: String?
  public var emoji: String?
  public var look: SpaceLook

  public init(id: String, name: String, symbol: String? = nil, emoji: String? = nil, look: SpaceLook) {
    self.id = id
    self.name = name
    self.symbol = symbol
    self.emoji = emoji
    self.look = look
  }
}

@MainActor
public protocol SpaceDirectory: AnyObject, Observable {
  var spaces: [SpaceEntry] { get }
  var currentSpaceID: String? { get }
  func selectSpace(id: String)
}

extension SpaceDirectory {
  public var currentSpace: SpaceEntry? {
    spaces.first { $0.id == currentSpaceID } ?? spaces.first
  }

  public func tabs(in snapshot: CoreTabsSnapshot, incognito: Bool) -> [CoreTab] {
    if incognito { return snapshot.tabs.filter(\.isPrivate) }
    let wanted = currentSpace?.id
    return snapshot.tabs.filter { tab in
      !tab.isPrivate && (spaces.isEmpty || (tab.spaceId ?? spaces.first?.id) == wanted)
    }
  }
}

nonisolated extension EnvironmentValues {
  @Entry public var spaceDirectory: (any SpaceDirectory)?
}
